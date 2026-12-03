//! Daemon bootstrap, durable EventDispatcher, RuntimeMonitor, and tmux Reconciler.

#![allow(dead_code)]

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, SecondsFormat, Utc};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};
use tracing_subscriber::fmt::MakeWriter;

use crate::adapters::ipc_client;
use crate::adapters::ipc_server;
use crate::adapters::runtime::TmuxAdapter;
use crate::adapters::web;
use crate::config::RavenConfig;
use crate::domain::telemetry::{HookEventType, compute_dedup_key, redact_json_args};
use crate::services::AppContext;
use crate::storage::DbHandle;
use crate::storage::migrations::migrate;
use crate::storage::repos::{agents_repo, events_repo, messages_repo, tickets_repo};

pub fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

#[derive(Clone)]
struct DualLogWriter {
    file: Arc<Mutex<BufWriter<File>>>,
}

struct DualLogGuard {
    file: Arc<Mutex<BufWriter<File>>>,
}

impl<'a> MakeWriter<'a> for DualLogWriter {
    type Writer = DualLogGuard;

    fn make_writer(&'a self) -> Self::Writer {
        DualLogGuard {
            file: Arc::clone(&self.file),
        }
    }
}

impl Write for DualLogGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        if let Ok(mut guard) = self.file.lock() {
            let _ = guard.write_all(buf);
            let _ = guard.flush();
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let _ = io::stderr().flush();
        if let Ok(mut guard) = self.file.lock() {
            let _ = guard.flush();
        }
        Ok(())
    }
}

pub fn rotate_log_pair(log_dir: &Path, current_name: &str, old_name: &str) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(log_dir)?;
    let current = log_dir.join(current_name);
    let old = log_dir.join(old_name);
    if current.exists() {
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
        std::fs::rename(&current, &old)?;
    }
    File::create(&current)?;
    Ok(current)
}

fn init_daemon_tracing(project_root: &Path) -> anyhow::Result<()> {
    let log_dir = project_root.join("src").join("log");
    let daemon_log_path = rotate_log_pair(&log_dir, "log.txt", "oldLog.txt")?;
    let _frontend_log_path = rotate_log_pair(&log_dir, "frontend.txt", "oldFrontend.txt")?;

    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&daemon_log_path)?;
    let writer = DualLogWriter {
        file: Arc::new(Mutex::new(BufWriter::new(file))),
    };

    let _ = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("raven=debug,tower_http=debug,info")),
        )
        .try_init();
    Ok(())
}

pub async fn run_daemon(project_root: &Path, raven_dir: &Path) -> anyhow::Result<()> {
    let pid_path = raven_dir.join("daemon.pid");
    let daemon_sock = raven_dir.join("ipc").join("daemon.sock");
    let telemetry_sock = raven_dir.join("ipc").join("telemetry.sock");

    if pid_path.exists() {
        if ipc_client::send_request(&daemon_sock, None, "daemon.ping", json!({}))
            .await
            .is_ok()
        {
            anyhow::bail!("RAVEN daemon is already running for this project");
        }
        let _ = std::fs::remove_file(&pid_path);
        let _ = std::fs::remove_file(&daemon_sock);
        let _ = std::fs::remove_file(&telemetry_sock);
    }

    init_daemon_tracing(project_root)?;
    info!(project_root = %project_root.display(), "daemon.boot.start");

    let config = RavenConfig::load_from_root(project_root)?;
    let db = DbHandle::open(raven_dir.join("raven.db"))?;
    migrate(&db)?;

    let reset_count = db
        .run(|conn| events_repo::reset_processing_events_on_boot(conn))
        .await?;
    if reset_count > 0 {
        warn!(reset_count, "daemon.boot.reset_processing_events");
    } else {
        debug!("daemon.boot.no_stale_processing_events");
    }

    let runtime = Arc::new(TmuxAdapter::new(config.tmux.clone()));
    let ctx = Arc::new(AppContext::new(
        project_root.to_path_buf(),
        raven_dir.to_path_buf(),
        config.clone(),
        db,
        runtime,
    ));

    reconcile_on_boot(&ctx).await;

    let pid_payload = json!({
        "pid": std::process::id(),
        "started_at": agents_repo::now_utc(),
        "project_root": project_root.display().to_string(),
        "http_port": config.server.http_port,
    });
    std::fs::write(&pid_path, pid_payload.to_string())?;
    info!(pid = std::process::id(), "daemon.pid.written");

    let (telemetry_tx, telemetry_rx) = mpsc::channel::<Value>(512);

    let ipc_ctx = Arc::clone(&ctx);
    let dsock_clone = daemon_sock.clone();
    tokio::spawn(async move {
        if let Err(e) = ipc_server::serve_daemon_socket(&dsock_clone, ipc_ctx).await {
            error!(error = %e, "daemon.ipc_socket.exited");
        }
    });

    let tsock_clone = telemetry_sock.clone();
    tokio::spawn(async move {
        if let Err(e) = ipc_server::serve_telemetry_socket(&tsock_clone, telemetry_tx).await {
            error!(error = %e, "daemon.telemetry_socket.exited");
        }
    });

    let disp_ctx = Arc::clone(&ctx);
    tokio::spawn(async move {
        run_dispatcher(disp_ctx).await;
    });

    let mon_ctx = Arc::clone(&ctx);
    tokio::spawn(async move {
        run_runtime_monitor(mon_ctx).await;
    });

    let stream_ctx = Arc::clone(&ctx);
    tokio::spawn(async move {
        run_terminal_streamer(stream_ctx).await;
    });

    let tel_ctx = Arc::clone(&ctx);
    tokio::spawn(async move {
        run_telemetry_consumer(tel_ctx, telemetry_rx).await;
    });

    let addr = format!("{}:{}", config.server.http_host, config.server.http_port);
    let listener = TcpListener::bind(&addr).await?;
    info!(%addr, "daemon.http.listening");
    let router = web::build_router(Arc::clone(&ctx));

    let shutdown_ctx = Arc::clone(&ctx);
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    info!("daemon.shutdown.signal_ctrl_c");
                }
                _ = shutdown_ctx.shutdown_notify.notified() => {
                    info!("daemon.shutdown.notified");
                }
            }
        })
        .await?;

    let _ = std::fs::remove_file(pid_path);
    let _ = std::fs::remove_file(daemon_sock);
    let _ = std::fs::remove_file(telemetry_sock);
    info!("daemon.shutdown.complete");
    Ok(())
}

async fn reconcile_on_boot(ctx: &AppContext) {
    let live_panes = match ctx.runtime.list_all_panes().await {
        Ok(p) => p,
        Err(e) => {
            warn!(error = %e, "reconcile_on_boot.list_panes_failed");
            return;
        }
    };
    let sessions = match ctx
        .db
        .run(|conn| agents_repo::list_runtime_sessions(conn))
        .await
    {
        Ok(s) => s,
        Err(e) => {
            error!(error = %e, "reconcile_on_boot.list_sessions_failed");
            return;
        }
    };
    info!(live_panes = live_panes.len(), sessions = sessions.len(), "reconcile_on_boot.start");

    for sess in sessions {
        let matched = live_panes
            .iter()
            .find(|p| p.pane_id == sess.tmux_pane_id)
            .or_else(|| live_panes.iter().find(|p| p.target() == sess.tmux_target));

        let aid = sess.agent_id.clone();
        if let Some(pane) = matched {
            let sname = pane.session_name.clone();
            let widx = pane.window_index.clone();
            let pidx = pane.pane_index.clone();
            let pid_str = pane.pane_id.clone();
            let target = pane.target();
            let ppid = pane.pane_pid;
            let cmd = pane.current_command.clone();
            info!(agent_id = %aid, pane_id = %pid_str, tmux_target = %target, cmd = %cmd, "reconcile_on_boot.matched");
            if let Err(e) = ctx
                .db
                .run(move |conn| {
                    agents_repo::update_reconciled_pane(
                        conn,
                        &aid,
                        &sname,
                        &widx,
                        &pidx,
                        &pid_str,
                        &target,
                        ppid,
                        Some(&cmd),
                        "unknown",
                    )?;
                    agents_repo::set_agent_availability(conn, &aid, "available")
                })
                .await
            {
                error!(error = %e, "reconcile_on_boot.update_matched_failed");
            }
        } else {
            warn!(agent_id = %aid, old_pane_id = %sess.tmux_pane_id, old_target = %sess.tmux_target, "reconcile_on_boot.disconnected");
            if let Err(e) = ctx
                .db
                .run(move |conn| {
                    agents_repo::update_runtime_state(conn, &aid, "disconnected", "probe", None)?;
                    agents_repo::set_agent_availability(conn, &aid, "offline")
                })
                .await
            {
                error!(error = %e, "reconcile_on_boot.mark_disconnected_failed");
            }
        }
    }
}

async fn run_runtime_monitor(ctx: Arc<AppContext>) {
    let interval_ms = ctx.config.daemon.pane_poll_interval_ms.max(250);
    loop {
        tokio::time::sleep(Duration::from_millis(interval_ms)).await;
        let Ok(sessions) = ctx
            .db
            .run(|conn| agents_repo::list_runtime_sessions(conn))
            .await
        else {
            continue;
        };

        for sess in sessions {
            let aid = sess.agent_id.clone();
            let agent_meta = ctx
                .db
                .run(move |conn| {
                    let agent = agents_repo::get_agent_by_id(conn, &aid)?;
                    let cli = match agent.as_ref().and_then(|a| a.profile_name.as_deref()) {
                        Some(p) => agents_repo::get_profile_cli_type(conn, p)?,
                        None => None,
                    };
                    Ok((agent, cli))
                })
                .await
                .ok();
            let Some((Some(agent), cli_opt)) = agent_meta else {
                continue;
            };
            let cli_type = cli_opt.unwrap_or_else(|| "custom".to_string());

            let recent_hook_working = sess.last_state_source == "hook"
                && sess.runtime_state == "working"
                && DateTime::parse_from_rfc3339(&sess.last_activity_at)
                    .map(|ts| (Utc::now() - ts.with_timezone(&Utc)).num_seconds() < 5)
                    .unwrap_or(false);

            let probe = match ctx
                .runtime
                .inspect_pane_state(&sess.tmux_pane_id, &cli_type, None, recent_hook_working)
                .await
            {
                Ok(p) => p,
                Err(e) => {
                    warn!(agent = %agent.name, pane_id = %sess.tmux_pane_id, error = %e, "runtime_monitor.probe_failed");
                    continue;
                }
            };

            let new_state = probe.state.as_str().to_string();
            if new_state != sess.runtime_state {
                info!(
                    agent = %agent.name,
                    from = %sess.runtime_state,
                    to = %new_state,
                    cmd = ?probe.current_command,
                    can_inject_wake = probe.can_inject_wake,
                    in_shell = probe.in_shell,
                    "runtime_monitor.state_changed"
                );
                let aid2 = sess.agent_id.clone();
                let aname = agent.name.clone();
                let cmd = probe.current_command.clone();
                let source = if recent_hook_working { "hook" } else { "probe" };
                let ns = new_state.clone();
                match ctx
                    .db
                    .transaction(move |conn| {
                        agents_repo::update_runtime_state(
                            conn,
                            &aid2,
                            &ns,
                            source,
                            cmd.as_deref(),
                        )?;
                        let payload = json!({ "agent_name": aname, "runtime_state": ns });
                        Ok(events_repo::append_stream_event(
                            conn,
                            "agent.status_changed",
                            "agent",
                            &aid2,
                            &payload.to_string(),
                        )?)
                    })
                    .await
                {
                    Ok(ev) => {
                        ctx.emit_broadcast(
                            ev.seq,
                            &ev.event_type,
                            ev.created_at,
                            serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
                        );
                    }
                    Err(e) => {
                        error!(agent = %agent.name, error = %e, "runtime_monitor.db_update_failed");
                    }
                }
            } else if new_state == "unknown" {
                debug!(
                    agent = %agent.name,
                    pane_id = %sess.tmux_pane_id,
                    cmd = ?probe.current_command,
                    "runtime_monitor.non_deterministic_unknown_state"
                );
            }
        }
    }
}

async fn run_terminal_streamer(ctx: Arc<AppContext>) {
    let interval_ms = ctx.config.daemon.terminal_stream_interval_ms.max(100);
    loop {
        tokio::time::sleep(Duration::from_millis(interval_ms)).await;
        let watched: Vec<String> = ctx
            .terminal_watchers
            .iter()
            .filter(|e| *e.value() > 0)
            .map(|e| e.key().clone())
            .collect();
        if watched.is_empty() {
            continue;
        }

        for name in watched {
            let n = name.clone();
            let sess = ctx
                .db
                .run(move |conn| {
                    let Some(a) = agents_repo::get_agent_by_name(conn, &n)? else {
                        return Ok(None);
                    };
                    agents_repo::get_runtime_session_by_agent_id(conn, &a.id)
                })
                .await
                .ok()
                .flatten();
            let Some(sess) = sess else {
                continue;
            };
            let snap = match ctx
                .runtime
                .capture_pane(
                    &sess.tmux_pane_id,
                    ctx.config.tmux.capture_scrollback_lines as usize,
                    true,
                )
                .await
            {
                Ok(s) => s,
                Err(e) => {
                    warn!(agent = %name, pane_id = %sess.tmux_pane_id, error = %e, "terminal_streamer.capture_failed");
                    continue;
                }
            };

            let changed = ctx
                .terminal_snapshots
                .get(&name)
                .map(|prev| *prev != snap)
                .unwrap_or(true);
            if changed {
                debug!(agent = %name, bytes = snap.len(), "terminal_streamer.snapshot_changed");
                ctx.terminal_snapshots.insert(name.clone(), snap.clone());
                ctx.emit_broadcast(
                    0,
                    "terminal.output",
                    agents_repo::now_utc(),
                    json!({ "agent_name": name, "content": snap }),
                );
            }
        }
    }
}

async fn run_dispatcher(ctx: Arc<AppContext>) {
    let poll_ms = ctx.config.daemon.dispatcher_poll_interval_ms;
    loop {
        tokio::select! {
            _ = ctx.dispatcher_wake.notified() => {}
            _ = tokio::time::sleep(Duration::from_millis(poll_ms)) => {}
        }

        let events = match ctx
            .db
            .run(|conn| events_repo::claim_due_pending_events(conn, 32))
            .await
        {
            Ok(ev) => ev,
            Err(e) => {
                error!(error = %e, "dispatcher.claim_events_failed");
                continue;
            }
        };

        for ev in events {
            debug!(event_id = ev.id, kind = %ev.event_kind, attempts = ev.attempts, "dispatcher.processing_event");
            let payload: Value = serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null);
            match ev.event_kind.as_str() {
                "dispatch_wake" => handle_dispatch_wake(&ctx, &ev, &payload).await,
                "provision_worktree" => handle_provision_worktree(&ctx, &ev, &payload).await,
                "cleanup_worktree" => handle_cleanup_worktree(&ctx, &ev, &payload).await,
                other => {
                    warn!(event_id = ev.id, kind = %other, "dispatcher.unknown_event_kind");
                    let _ = ctx
                        .db
                        .run(move |conn| events_repo::mark_pending_event_done(conn, ev.id))
                        .await;
                }
            }
        }
    }
}

async fn handle_dispatch_wake(ctx: &AppContext, ev: &events_repo::PendingEvent, payload: &Value) {
    let agent_id = payload
        .get("agent_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let eid = ev.id;

    let session_info = ctx
        .db
        .run({
            let aid = agent_id.clone();
            move |conn| {
                let sess = agents_repo::get_runtime_session_by_agent_id(conn, &aid)?;
                let agent = agents_repo::get_agent_by_id(conn, &aid)?;
                let cli = match agent.as_ref().and_then(|a| a.profile_name.as_deref()) {
                    Some(p) => agents_repo::get_profile_cli_type(conn, p)?,
                    None => None,
                };
                Ok((sess, cli))
            }
        })
        .await
        .ok();

    let Some((Some(sess), cli_opt)) = session_info else {
        warn!(event_id = eid, agent_id = %agent_id, "dispatch_wake.missing_session_dead_letter");
        let _ = ctx
            .db
            .run(move |conn| events_repo::mark_pending_event_dead_letter(conn, eid, "no session"))
            .await;
        return;
    };

    let cli_type = cli_opt.unwrap_or_else(|| "custom".to_string());
    match ctx
        .runtime
        .inspect_pane_state(&sess.tmux_pane_id, &cli_type, None, false)
        .await
    {
        Ok(p) => {
            if p.can_inject_wake && !p.in_shell {
                match ctx
                    .runtime
                    .send_keys_two_step(&sess.tmux_pane_id, &ctx.config.daemon.wake_message)
                    .await
                {
                    Ok(()) => {
                        info!(event_id = eid, agent_id = %agent_id, pane_id = %sess.tmux_pane_id, "dispatch_wake.delivered");
                        let aid2 = agent_id.clone();
                        let _ = ctx
                            .db
                            .transaction(move |conn| {
                                messages_repo::mark_notifications_dispatched(conn, &aid2)?;
                                events_repo::mark_pending_event_done(conn, eid)?;
                                Ok(())
                            })
                            .await;
                        return;
                    }
                    Err(e) => {
                        warn!(event_id = eid, agent_id = %agent_id, error = %e, "dispatch_wake.send_keys_failed");
                    }
                }
            } else {
                warn!(
                    event_id = eid,
                    agent_id = %agent_id,
                    state = %p.state.as_str(),
                    can_inject_wake = p.can_inject_wake,
                    in_shell = p.in_shell,
                    "dispatch_wake.pane_not_ready_non_deterministic"
                );
            }
        }
        Err(e) => {
            warn!(event_id = eid, agent_id = %agent_id, error = %e, "dispatch_wake.probe_failed");
        }
    }

    let next_attempts = ev.attempts + 1;
    if next_attempts >= ctx.config.daemon.wake_retry_max_attempts as i64 {
        error!(event_id = eid, agent_id = %agent_id, attempts = next_attempts, "dispatch_wake.max_retries_dead_letter");
        let _ = ctx
            .db
            .run(move |conn| {
                events_repo::mark_pending_event_dead_letter(conn, eid, "max wake retries exceeded")
            })
            .await;
    } else {
        let backoff_ms = (500i64 * (1i64 << ev.attempts.min(6))).min(30_000);
        let next_at = (Utc::now() + ChronoDuration::milliseconds(backoff_ms))
            .to_rfc3339_opts(SecondsFormat::Secs, true);
        warn!(event_id = eid, agent_id = %agent_id, next_attempts, backoff_ms, "dispatch_wake.rescheduled");
        let _ = ctx
            .db
            .run(move |conn| {
                events_repo::reschedule_pending_event(
                    conn,
                    eid,
                    next_attempts,
                    &next_at,
                    "pane busy or unavailable",
                )
            })
            .await;
    }
}

async fn handle_provision_worktree(
    ctx: &AppContext,
    ev: &events_repo::PendingEvent,
    payload: &Value,
) {
    let eid = ev.id;
    let ticket_id = payload
        .get("ticket_id")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let assignment_id = payload
        .get("assignment_id")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let agent_id = payload
        .get("agent_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let base_ref = payload.get("base_ref").and_then(|v| v.as_str());

    match ctx
        .git
        .create_worktree(ticket_id, assignment_id, base_ref)
        .await
    {
        Ok(wt) => {
            info!(event_id = eid, ticket_id, assignment_id, branch = %wt.branch, "provision_worktree.created");
            let path_str = wt.path.display().to_string();
            let _ = ctx
                .db
                .transaction(move |conn| {
                    tickets_repo::upsert_workspace(
                        conn,
                        ticket_id,
                        assignment_id,
                        &agent_id,
                        &path_str,
                        &wt.branch,
                        &wt.base_commit,
                        "active",
                    )?;
                    events_repo::mark_pending_event_done(conn, eid)?;
                    Ok(())
                })
                .await;
        }
        Err(e) => {
            error!(event_id = eid, ticket_id, assignment_id, error = %e, "provision_worktree.failed");
            let msg = e.to_string();
            let _ = ctx
                .db
                .run(move |conn| events_repo::mark_pending_event_dead_letter(conn, eid, &msg))
                .await;
        }
    }
}

async fn handle_cleanup_worktree(
    ctx: &AppContext,
    ev: &events_repo::PendingEvent,
    payload: &Value,
) {
    let eid = ev.id;
    let path = payload
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let assignment_status = payload
        .get("assignment_status")
        .and_then(|v| v.as_str())
        .unwrap_or("completed");
    let lifecycle_state = payload
        .get("lifecycle_state")
        .and_then(|v| v.as_str())
        .unwrap_or("merged");

    match ctx
        .git
        .cleanup_worktree(&PathBuf::from(path), assignment_status, lifecycle_state)
        .await
    {
        Ok(()) => {
            info!(event_id = eid, %path, "cleanup_worktree.done");
            let _ = ctx
                .db
                .run(move |conn| events_repo::mark_pending_event_done(conn, eid))
                .await;
        }
        Err(e) => {
            error!(event_id = eid, %path, error = %e, "cleanup_worktree.failed");
            let msg = e.to_string();
            let _ = ctx
                .db
                .run(move |conn| events_repo::mark_pending_event_dead_letter(conn, eid, &msg))
                .await;
        }
    }
}

async fn run_telemetry_consumer(ctx: Arc<AppContext>, mut rx: mpsc::Receiver<Value>) {
    while let Some(val) = rx.recv().await {
        let raw_event = val
            .get("event")
            .and_then(|v| v.as_str())
            .unwrap_or("PostToolUse");
        let event_type = HookEventType::parse(raw_event)
            .map(|e| e.as_str())
            .unwrap_or("PostToolUse")
            .to_string();
        let tool_name = val
            .get("tool")
            .or_else(|| val.get("args").and_then(|a| a.get("tool_name")))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let agent_name = val
            .get("agent")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let pane_id = val
            .get("pane_id")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let subagent_id = val
            .get("args")
            .and_then(|a| a.get("subagent_id").or_else(|| a.get("session_id")))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let args = val
            .get("args")
            .cloned()
            .unwrap_or_else(|| Value::Object(Default::default()));
        let redacted = redact_json_args(&args, &ctx.config.security.redact_keys);
        let args_str = redacted.to_string();
        let observed_at = val
            .get("timestamp")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(agents_repo::now_utc);

        match ctx
            .db
            .transaction(move |conn| {
                let agent = match agent_name.as_deref() {
                    Some(name) => agents_repo::get_agent_by_name(conn, name)?,
                    None => match pane_id.as_deref() {
                        Some(pid) => agents_repo::get_agent_by_pane_id(conn, pid)?,
                        None => None,
                    },
                };
                let agent_id_opt = agent.as_ref().map(|a| a.id.clone());
                let agent_id_str = agent_id_opt.as_deref().unwrap_or("");
                let dedup = compute_dedup_key(
                    agent_id_str,
                    &event_type,
                    tool_name.as_deref(),
                    &observed_at,
                    &args_str,
                );
                let inserted = events_repo::insert_evidence_event_ignore_dup(
                    conn,
                    &dedup,
                    &event_type,
                    agent_id_opt.as_deref(),
                    None,
                    agent.as_ref().and_then(|a| a.current_assignment_id),
                    tool_name.as_deref(),
                    &args_str,
                    None,
                    &observed_at,
                )?;

                if let Some(ref aid) = agent_id_opt {
                    if matches!(event_type.as_str(), "PostToolUse" | "SessionStart") {
                        agents_repo::update_runtime_state(conn, aid, "working", "hook", None)?;
                    }
                    if event_type == "SessionStart"
                        && let Some(ref sid) = subagent_id
                    {
                        agents_repo::upsert_subagent_node(
                            conn, sid, aid, None, None, sid, "subagent",
                        )?;
                    } else if event_type == "SubagentStop"
                        && let Some(ref sid) = subagent_id
                    {
                        agents_repo::complete_subagent_node(conn, sid, "completed")?;
                    }
                }

                if inserted {
                    debug!(event_type = %event_type, agent_id = ?agent_id_opt, tool = ?tool_name, "telemetry.ingested");
                    let payload = json!({
                        "event_type": event_type,
                        "agent_id": agent_id_opt,
                        "tool_name": tool_name,
                        "observed_at": observed_at,
                    });
                    Ok(Some(events_repo::append_stream_event(
                        conn,
                        "evidence.appended",
                        "evidence",
                        &dedup,
                        &payload.to_string(),
                    )?))
                } else {
                    debug!(event_type = %event_type, agent_id = ?agent_id_opt, "telemetry.deduplicated");
                    Ok(None)
                }
            })
            .await
        {
            Ok(Some(ev)) => {
                ctx.emit_broadcast(
                    ev.seq,
                    &ev.event_type,
                    ev.created_at,
                    serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null),
                );
            }
            Ok(None) => {}
            Err(e) => {
                error!(error = %e, "telemetry.db_failed");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::rotate_log_pair;

    #[test]
    fn rotate_log_pair_moves_existing_to_old_and_creates_fresh() {
        let dir = tempfile::tempdir().expect("tempdir");
        let current = dir.path().join("log.txt");
        let old = dir.path().join("oldLog.txt");

        std::fs::write(&current, "first run").expect("write initial");
        let created = rotate_log_pair(dir.path(), "log.txt", "oldLog.txt").expect("first rotate");
        assert_eq!(created, current);
        assert_eq!(std::fs::read_to_string(&old).expect("read old"), "first run");
        assert_eq!(std::fs::read_to_string(&current).expect("read fresh"), "");

        std::fs::write(&current, "second run").expect("write second");
        rotate_log_pair(dir.path(), "log.txt", "oldLog.txt").expect("second rotate");
        assert_eq!(std::fs::read_to_string(&old).expect("read rotated old"), "second run");
        assert_eq!(std::fs::read_to_string(&current).expect("read second fresh"), "");
    }
}
