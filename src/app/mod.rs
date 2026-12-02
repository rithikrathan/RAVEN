//! Daemon bootstrap, durable EventDispatcher, and tmux Reconciler.

#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Duration as ChronoDuration, SecondsFormat, Utc};
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use crate::adapters::ipc_server;
use crate::adapters::runtime::TmuxAdapter;
use crate::adapters::web;
use crate::config::RavenConfig;
use crate::services::AppContext;
use crate::storage::DbHandle;
use crate::storage::migrations::migrate;
use crate::storage::repos::{agents_repo, events_repo};

pub fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

pub async fn run_daemon(project_root: &Path, raven_dir: &Path) -> anyhow::Result<()> {
    let config = RavenConfig::load_from_root(project_root)?;
    let db = DbHandle::open(raven_dir.join("raven.db"))?;
    migrate(&db)?;

    db.run(|conn| events_repo::reset_processing_events_on_boot(conn)).await?;

    let runtime = Arc::new(TmuxAdapter::new(config.tmux.clone()));
    let ctx = Arc::new(AppContext::new(
        project_root.to_path_buf(),
        raven_dir.to_path_buf(),
        config.clone(),
        db,
        runtime,
    ));

    reconcile_on_boot(&ctx).await;

    let pid_path = raven_dir.join("daemon.pid");
    let pid_payload = serde_json::json!({
        "pid": std::process::id(),
        "project_root": project_root.display().to_string(),
        "http_port": config.server.http_port,
    });
    std::fs::write(&pid_path, pid_payload.to_string())?;

    let (telemetry_tx, telemetry_rx) = mpsc::channel::<Value>(512);
    let daemon_sock = raven_dir.join("ipc").join("daemon.sock");
    let telemetry_sock = raven_dir.join("ipc").join("telemetry.sock");

    let ipc_ctx = Arc::clone(&ctx);
    tokio::spawn(async move {
        let _ = ipc_server::serve_daemon_socket(&daemon_sock, ipc_ctx).await;
    });

    tokio::spawn(async move {
        let _ = ipc_server::serve_telemetry_socket(&telemetry_sock, telemetry_tx).await;
    });

    let disp_ctx = Arc::clone(&ctx);
    tokio::spawn(async move {
        run_dispatcher(disp_ctx).await;
    });

    let tel_ctx = Arc::clone(&ctx);
    tokio::spawn(async move {
        run_telemetry_consumer(tel_ctx, telemetry_rx).await;
    });

    let addr = format!("{}:{}", config.server.http_host, config.server.http_port);
    let listener = TcpListener::bind(&addr).await?;
    let router = web::build_router(Arc::clone(&ctx));

    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;

    let _ = std::fs::remove_file(pid_path);
    Ok(())
}

async fn reconcile_on_boot(ctx: &AppContext) {
    let Ok(live_panes) = ctx.runtime.list_all_panes().await else {
        return;
    };
    let Ok(sessions) = ctx.db.run(|conn| agents_repo::list_runtime_sessions(conn)).await else {
        return;
    };

    for sess in sessions {
        let found = live_panes.iter().find(|p| p.pane_id == sess.tmux_pane_id);
        let state = if found.is_some() {
            "unknown"
        } else {
            "disconnected"
        };
        let cmd = found.map(|p| p.current_command.clone());
        let aid = sess.agent_id.clone();
        let _ = ctx
            .db
            .run(move |conn| {
                agents_repo::update_runtime_state(conn, &aid, state, "probe", cmd.as_deref())
            })
            .await;
    }
}

async fn run_dispatcher(ctx: Arc<AppContext>) {
    let poll_ms = ctx.config.daemon.dispatcher_poll_interval_ms;
    loop {
        tokio::select! {
            _ = ctx.dispatcher_wake.notified() => {}
            _ = tokio::time::sleep(Duration::from_millis(poll_ms)) => {}
        }

        let Ok(events) = ctx
            .db
            .run(|conn| events_repo::claim_due_pending_events(conn, 32))
            .await
        else {
            continue;
        };

        for ev in events {
            if ev.event_kind == "dispatch_wake" {
                let payload: Value = serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null);
                let agent_id = payload
                    .get("agent_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();

                let sess = ctx
                    .db
                    .run({
                        let aid = agent_id.clone();
                        move |conn| agents_repo::get_runtime_session_by_agent_id(conn, &aid)
                    })
                    .await
                    .ok()
                    .flatten();

                let Some(sess) = sess else {
                    let _ = ctx
                        .db
                        .run(move |conn| {
                            events_repo::mark_pending_event_dead_letter(conn, ev.id, "no session")
                        })
                        .await;
                    continue;
                };

                let probe = ctx
                    .runtime
                    .inspect_pane_state(&sess.tmux_pane_id, "custom", None, false)
                    .await;
                match probe {
                    Ok(p) if p.can_inject_wake && !p.in_shell => {
                        if ctx
                            .runtime
                            .send_keys_two_step(&sess.tmux_pane_id, &ctx.config.daemon.wake_message)
                            .await
                            .is_ok()
                        {
                            let _ = ctx
                                .db
                                .run(move |conn| events_repo::mark_pending_event_done(conn, ev.id))
                                .await;
                            continue;
                        }
                    }
                    _ => {}
                }

                let next_attempts = ev.attempts + 1;
                if next_attempts >= ctx.config.daemon.wake_retry_max_attempts as i64 {
                    let _ = ctx
                        .db
                        .run(move |conn| {
                            events_repo::mark_pending_event_dead_letter(
                                conn,
                                ev.id,
                                "max wake retries exceeded",
                            )
                        })
                        .await;
                } else {
                    let backoff_ms = (500i64 * (1i64 << ev.attempts.min(6))).min(30_000);
                    let next_at = (Utc::now() + ChronoDuration::milliseconds(backoff_ms))
                        .to_rfc3339_opts(SecondsFormat::Secs, true);
                    let _ = ctx
                        .db
                        .run(move |conn| {
                            events_repo::reschedule_pending_event(
                                conn,
                                ev.id,
                                next_attempts,
                                &next_at,
                                "pane busy or unavailable",
                            )
                        })
                        .await;
                }
            } else {
                let _ = ctx
                    .db
                    .run(move |conn| events_repo::mark_pending_event_done(conn, ev.id))
                    .await;
            }
        }
    }
}

async fn run_telemetry_consumer(ctx: Arc<AppContext>, mut rx: mpsc::Receiver<Value>) {
    while let Some(val) = rx.recv().await {
        let event_type = val
            .get("event")
            .and_then(|v| v.as_str())
            .unwrap_or("PostToolUse")
            .to_string();
        let tool_name = val
            .get("tool")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let agent_name = val
            .get("agent")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let args = val.get("args").cloned().unwrap_or(Value::Object(Default::default()));
        let redacted =
            crate::domain::telemetry::redact_json_args(&args, &ctx.config.security.redact_keys);
        let args_str = redacted.to_string();
        let observed_at = val
            .get("timestamp")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(agents_repo::now_utc);

        let _ = ctx
            .db
            .run(move |conn| {
                let agent = match agent_name.as_deref() {
                    Some(name) => agents_repo::get_agent_by_name(conn, name)?,
                    None => None,
                };
                let agent_id = agent.as_ref().map(|a| a.id.as_str()).unwrap_or("");
                let dedup = crate::domain::telemetry::compute_dedup_key(
                    agent_id,
                    &event_type,
                    tool_name.as_deref(),
                    &observed_at,
                    &args_str,
                );
                events_repo::insert_evidence_event_ignore_dup(
                    conn,
                    &dedup,
                    &event_type,
                    agent.as_ref().map(|a| a.id.as_str()),
                    None,
                    agent.as_ref().and_then(|a| a.current_assignment_id),
                    tool_name.as_deref(),
                    &args_str,
                    None,
                    &observed_at,
                )?;
                Ok(())
            })
            .await;
    }
}
