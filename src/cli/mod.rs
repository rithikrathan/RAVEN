//! Command-line interface definitions and dispatch.

pub mod init;

use std::io::Read;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use serde_json::json;

use crate::adapters::{ipc_client, mcp};
use crate::app;
use crate::config::RAVEN_DIR;
use crate::storage::DbHandle;
use crate::storage::migrations::migrate;
use crate::storage::repos::agents_repo;

#[derive(Parser)]
#[command(name = "raven", about = "RAVEN multi-agent coordination server")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Initialize `.raven/` and SQLite database in the current project root.
    Init,
    /// Manage the `ravend` background daemon.
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
    /// Register the current tmux pane as an agent.
    Register {
        #[arg(long)]
        here: bool,
        #[arg(short, long)]
        name: String,
        #[arg(short, long, default_value = "coder")]
        role: String,
        #[arg(long, default_value = "light")]
        tier: String,
        #[arg(long)]
        heavy: bool,
        #[arg(long, default_value = "custom")]
        cli: String,
    },
    /// Unregister or mark an agent offline.
    Unregister {
        #[arg(short, long)]
        name: String,
        #[arg(long)]
        remove: bool,
    },
    /// List registered agents.
    Agents,
    /// Run MCP JSON-RPC 2.0 stdio server.
    Mcp {
        #[arg(long)]
        agent: Option<String>,
    },
    /// Ingest a CLI hook event from stdin.
    Hook {
        event: String,
        #[arg(long)]
        agent: Option<String>,
    },
    /// Print the web dashboard URL.
    Web,
}

#[derive(Subcommand)]
pub enum DaemonAction {
    /// Start `ravend` (detached by default, or `--foreground`).
    Start {
        #[arg(long)]
        foreground: bool,
    },
    /// Stop the running `ravend` daemon cleanly (never kills tmux panes).
    Stop,
    /// Query daemon status.
    Status,
}

pub async fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let cwd = std::env::current_dir()?;

    let is_foreground_daemon = matches!(
        cli.command,
        Commands::Daemon {
            action: DaemonAction::Start { foreground: true }
        }
    );
    if !is_foreground_daemon {
        app::init_tracing();
    }

    match cli.command {
        Commands::Init => {
            let res = init::init_workspace(&cwd)?;
            let raven_dir = res.root.join(RAVEN_DIR);
            let db = DbHandle::open(raven_dir.join("raven.db"))?;
            migrate(&db)?;
            let root_str = res.root.display().to_string();
            let proj_name = res
                .root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("raven")
                .to_string();
            db.run(move |conn| {
                agents_repo::upsert_project_meta(conn, "project_name", &proj_name)?;
                agents_repo::upsert_project_meta(conn, "project_root", &root_str)?;
                Ok(())
            })
            .await?;
            println!("Initialized RAVEN at {}", res.root.display());
        }
        Commands::Daemon { action } => {
            let (root, raven_dir) = find_raven_root(&cwd)?;
            match action {
                DaemonAction::Start { foreground } => {
                    if foreground {
                        app::run_daemon(&root, &raven_dir).await?;
                    } else {
                        spawn_detached_daemon(&raven_dir)?;
                    }
                }
                DaemonAction::Stop => {
                    let sock = raven_dir.join("ipc").join("daemon.sock");
                    match ipc_client::send_request(&sock, None, "daemon.shutdown", json!({})).await
                    {
                        Ok(_) => println!("RAVEN daemon stopping."),
                        Err(e) => anyhow::bail!("failed to stop daemon: {e}"),
                    }
                }
                DaemonAction::Status => {
                    let sock = raven_dir.join("ipc").join("daemon.sock");
                    let val =
                        ipc_client::send_request(&sock, None, "daemon.status", json!({})).await?;
                    println!("{}", serde_json::to_string_pretty(&val)?);
                }
            }
        }
        Commands::Register {
            here,
            name,
            role,
            tier,
            heavy,
            cli,
        } => {
            if !here {
                anyhow::bail!("use `raven register --here -n <name>` inside a tmux pane");
            }
            let pane_id = std::env::var("TMUX_PANE")
                .map_err(|_| anyhow::anyhow!("TMUX_PANE is not set; run inside tmux"))?;
            let (_, raven_dir) = find_raven_root(&cwd)?;
            let sock = raven_dir.join("ipc").join("daemon.sock");
            let res = ipc_client::send_request(
                &sock,
                None,
                "agent.register",
                json!({
                    "name": name,
                    "role": role,
                    "tier": if heavy { "heavy" } else { &tier },
                    "requires_approval": heavy || tier == "heavy",
                    "cli_type": cli,
                    "pane_id": pane_id,
                }),
            )
            .await?;

            if let Some(token) = res.get("auth_token").and_then(|v| v.as_str()) {
                let tokens_dir = raven_dir.join("tokens");
                std::fs::create_dir_all(&tokens_dir)?;
                let token_path = tokens_dir.join(format!("{name}.token"));
                std::fs::write(&token_path, token)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o600))?;
                }
            }
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Unregister { name, remove } => {
            let (_, raven_dir) = find_raven_root(&cwd)?;
            let sock = raven_dir.join("ipc").join("daemon.sock");
            let val = ipc_client::send_request(
                &sock,
                None,
                "agent.unregister",
                json!({ "name": name, "remove": remove }),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Agents => {
            let (_, raven_dir) = find_raven_root(&cwd)?;
            let sock = raven_dir.join("ipc").join("daemon.sock");
            let val = ipc_client::send_request(&sock, None, "agent.list", json!({})).await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Mcp { agent } => {
            let (_, raven_dir) = find_raven_root(&cwd)?;
            let agent_name = if let Some(name) = agent.or_else(|| std::env::var("RAVEN_AGENT_NAME").ok()) {
                name
            } else {
                let pane_id = std::env::var("TMUX_PANE").map_err(|_| {
                    anyhow::anyhow!("pass --agent <name>, set RAVEN_AGENT_NAME, or run inside a registered tmux pane")
                })?;
                let db = DbHandle::open(raven_dir.join("raven.db"))?;
                let pid = pane_id.clone();
                let found = db
                    .run(move |conn| agents_repo::get_agent_by_pane_id(conn, &pid))
                    .await?;
                found
                    .ok_or_else(|| {
                        anyhow::anyhow!("no registered agent found for TMUX_PANE {pane_id}; run `raven register --here -n <name>`")
                    })?
                    .name
            };
            let auth_token = std::env::var("RAVEN_AGENT_TOKEN").or_else(|_| {
                std::fs::read_to_string(
                    raven_dir.join("tokens").join(format!("{agent_name}.token")),
                )
                .map(|s| s.trim().to_string())
            })?;
            let sock = raven_dir.join("ipc").join("daemon.sock");
            mcp::run_mcp_stdio(&sock, agent_name, auth_token).await?;
        }
        Commands::Hook { event, agent } => {
            let (_, raven_dir) = find_raven_root(&cwd)?;
            let mut buf = String::new();
            std::io::stdin().read_to_string(&mut buf)?;
            let payload: serde_json::Value =
                serde_json::from_str(buf.trim()).unwrap_or_else(|_| json!({}));
            let sock = raven_dir.join("ipc").join("telemetry.sock");
            let pane_id = std::env::var("TMUX_PANE").ok();
            let _ = ipc_client::send_telemetry(
                &sock,
                json!({
                    "event": event,
                    "agent": agent,
                    "pane_id": pane_id,
                    "args": payload,
                }),
            )
            .await;
        }
        Commands::Web => {
            let (root, _) = find_raven_root(&cwd)?;
            let cfg = crate::config::RavenConfig::load_from_root(&root)?;
            println!("http://{}:{}", cfg.server.http_host, cfg.server.http_port);
        }
    }

    Ok(())
}

fn spawn_detached_daemon(raven_dir: &Path) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let log_dir = raven_dir.join("logs");
    std::fs::create_dir_all(&log_dir)?;
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_dir.join("ravend.log"))?;
    let err_file = log_file.try_clone()?;

    let child = std::process::Command::new(exe)
        .args(["daemon", "start", "--foreground"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(log_file))
        .stderr(std::process::Stdio::from(err_file))
        .spawn()?;
    println!("Started RAVEN daemon (pid {})", child.id());
    Ok(())
}

fn find_raven_root(start: &Path) -> anyhow::Result<(PathBuf, PathBuf)> {
    let mut cur = start.to_path_buf();
    loop {
        let candidate = cur.join(".raven");
        if candidate.is_dir() {
            return Ok((cur, candidate));
        }
        if !cur.pop() {
            anyhow::bail!("not inside a RAVEN workspace (run `raven init` first)");
        }
    }
}
