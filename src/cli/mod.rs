//! Command-line interface definitions and dispatch.

pub mod init;

use std::io::Read;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use serde_json::json;

use crate::adapters::{ipc_client, mcp};
use crate::app;

#[derive(Parser)]
#[command(name = "raven", about = "RAVEN multi-agent coordination server")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Initialize `.raven/` in the current project root.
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
    /// Start `ravend` in the foreground.
    Start {
        #[arg(long)]
        foreground: bool,
    },
    /// Query daemon status.
    Status,
}

pub async fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let cwd = std::env::current_dir()?;

    match cli.command {
        Commands::Init => {
            let res = init::init_workspace(&cwd)?;
            println!("Initialized RAVEN at {}", res.root.display());
        }
        Commands::Daemon { action } => {
            let (root, raven_dir) = find_raven_root(&cwd)?;
            match action {
                DaemonAction::Start { .. } => {
                    app::run_daemon(&root, &raven_dir).await?;
                }
                DaemonAction::Status => {
                    let sock = raven_dir.join("ipc").join("daemon.sock");
                    let val = ipc_client::send_request(&sock, None, "daemon.status", json!({})).await?;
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
        Commands::Agents => {
            let (_, raven_dir) = find_raven_root(&cwd)?;
            let sock = raven_dir.join("ipc").join("daemon.sock");
            let val = ipc_client::send_request(&sock, None, "agent.list", json!({})).await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Mcp { agent } => {
            let (_, raven_dir) = find_raven_root(&cwd)?;
            let agent_name = agent
                .or_else(|| std::env::var("RAVEN_AGENT_NAME").ok())
                .ok_or_else(|| anyhow::anyhow!("pass --agent <name> or set RAVEN_AGENT_NAME"))?;
            let auth_token = std::env::var("RAVEN_AGENT_TOKEN").or_else(|_| {
                std::fs::read_to_string(raven_dir.join("tokens").join(format!("{agent_name}.token")))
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
            let _ = ipc_client::send_request(
                &sock,
                None,
                "hook",
                json!({
                    "event": event,
                    "agent": agent,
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
