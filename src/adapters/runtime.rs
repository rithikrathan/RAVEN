//! RuntimeAdapter trait and TmuxAdapter implementation.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use regex::Regex;
use tokio::process::Command;
use tracing::{debug, error, warn};

use crate::config::TmuxConfig;
use crate::domain::agents::RuntimeState;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub struct PaneInfo {
    pub session_name: String,
    pub window_index: String,
    pub pane_index: String,
    pub pane_id: String,
    pub pane_pid: Option<i64>,
    pub current_command: String,
    pub pane_active: bool,
    pub pane_in_mode: bool,
}

impl PaneInfo {
    pub fn target(&self) -> String {
        format!(
            "{}:{}.{}",
            self.session_name, self.window_index, self.pane_index
        )
    }
}

#[derive(Debug, Clone)]
pub struct PaneProbe {
    pub state: RuntimeState,
    pub can_inject_wake: bool,
    pub can_inject_direct: bool,
    pub in_shell: bool,
    pub current_command: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("pane `{0}` not found")]
    PaneNotFound(String),

    #[error("tmux command failed: {0}")]
    CommandFailed(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub trait RuntimeAdapter: Send + Sync {
    fn resolve_pane_by_id<'a>(
        &'a self,
        pane_id: &'a str,
    ) -> BoxFuture<'a, Result<PaneInfo, RuntimeError>>;
    fn list_all_panes<'a>(&'a self) -> BoxFuture<'a, Result<Vec<PaneInfo>, RuntimeError>>;
    fn inspect_pane_state<'a>(
        &'a self,
        pane_id: &'a str,
        cli_type: &'a str,
        custom_regex: Option<&'a str>,
        recent_hook_working: bool,
    ) -> BoxFuture<'a, Result<PaneProbe, RuntimeError>>;
    fn send_keys_two_step<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<(), RuntimeError>>;
    fn capture_pane<'a>(
        &'a self,
        pane_id: &'a str,
        scrollback_lines: usize,
        preserve_ansi: bool,
    ) -> BoxFuture<'a, Result<String, RuntimeError>>;
}

pub struct TmuxAdapter {
    pub config: TmuxConfig,
}

impl TmuxAdapter {
    pub fn new(config: TmuxConfig) -> Self {
        Self { config }
    }
}

impl RuntimeAdapter for TmuxAdapter {
    fn resolve_pane_by_id<'a>(
        &'a self,
        pane_id: &'a str,
    ) -> BoxFuture<'a, Result<PaneInfo, RuntimeError>> {
        Box::pin(async move {
            let output = Command::new("tmux")
                .args([
                    "display-message",
                    "-p",
                    "-t",
                    pane_id,
                    "#{session_name}\t#{window_index}\t#{pane_index}\t#{pane_id}\t#{pane_pid}\t#{pane_current_command}\t#{pane_active}\t#{pane_in_mode}",
                ])
                .output()
                .await?;
            if !output.status.success() {
                return Err(RuntimeError::PaneNotFound(pane_id.to_string()));
            }
            let line = String::from_utf8_lossy(&output.stdout);
            parse_pane_line(line.trim())
                .ok_or_else(|| RuntimeError::CommandFailed(format!("invalid pane output: {line}")))
        })
    }

    fn list_all_panes<'a>(&'a self) -> BoxFuture<'a, Result<Vec<PaneInfo>, RuntimeError>> {
        Box::pin(async move {
            let output = Command::new("tmux")
                .args([
                    "list-panes",
                    "-a",
                    "-F",
                    "#{session_name}\t#{window_index}\t#{pane_index}\t#{pane_id}\t#{pane_pid}\t#{pane_current_command}\t#{pane_active}\t#{pane_in_mode}",
                ])
                .output()
                .await?;
            if !output.status.success() {
                return Ok(Vec::new());
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(stdout
                .lines()
                .filter_map(|line| parse_pane_line(line.trim()))
                .collect())
        })
    }

    fn inspect_pane_state<'a>(
        &'a self,
        pane_id: &'a str,
        cli_type: &'a str,
        custom_regex: Option<&'a str>,
        recent_hook_working: bool,
    ) -> BoxFuture<'a, Result<PaneProbe, RuntimeError>> {
        Box::pin(async move {
            let pane = match self.resolve_pane_by_id(pane_id).await {
                Ok(p) => p,
                Err(RuntimeError::PaneNotFound(_)) => {
                    warn!(pane_id, "tmux.inspect.pane_not_found");
                    return Ok(PaneProbe {
                        state: RuntimeState::Disconnected,
                        can_inject_wake: false,
                        can_inject_direct: false,
                        in_shell: false,
                        current_command: None,
                    });
                }
                Err(e) => {
                    warn!(pane_id, error = %e, "tmux.inspect.resolve_failed");
                    return Err(e);
                }
            };

            if recent_hook_working {
                return Ok(PaneProbe {
                    state: RuntimeState::Working,
                    can_inject_wake: false,
                    can_inject_direct: false,
                    in_shell: false,
                    current_command: Some(pane.current_command),
                });
            }

            if pane.pane_in_mode {
                return Ok(PaneProbe {
                    state: RuntimeState::Waiting,
                    can_inject_wake: false,
                    can_inject_direct: false,
                    in_shell: false,
                    current_command: Some(pane.current_command),
                });
            }

            if self
                .config
                .shell_commands
                .iter()
                .any(|s| s == &pane.current_command)
            {
                return Ok(PaneProbe {
                    state: RuntimeState::Stopped,
                    can_inject_wake: false,
                    can_inject_direct: true,
                    in_shell: true,
                    current_command: Some(pane.current_command),
                });
            }

            let captured = self.capture_pane(pane_id, 15, false).await?;
            let tail = captured
                .lines()
                .rev()
                .filter(|l| !l.trim().is_empty())
                .take(5)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");

            let pattern = custom_regex.or_else(|| {
                self.config
                    .prompt_patterns
                    .iter()
                    .find(|p| p.cli == cli_type)
                    .map(|p| p.regex.as_str())
            });

            if let Some(pat) = pattern
                && let Ok(re) = Regex::new(pat)
                && re.is_match(&tail)
            {
                debug!(pane_id, cli_type, cmd = %pane.current_command, "tmux.inspect.idle");
                return Ok(PaneProbe {
                    state: RuntimeState::Idle,
                    can_inject_wake: true,
                    can_inject_direct: true,
                    in_shell: false,
                    current_command: Some(pane.current_command),
                });
            }

            debug!(
                pane_id,
                cli_type,
                cmd = %pane.current_command,
                tail_preview = %tail.chars().take(120).collect::<String>(),
                "tmux.inspect.unknown_non_deterministic"
            );
            Ok(PaneProbe {
                state: RuntimeState::Unknown,
                can_inject_wake: false,
                can_inject_direct: false,
                in_shell: false,
                current_command: Some(pane.current_command),
            })
        })
    }

    fn send_keys_two_step<'a>(
        &'a self,
        pane_id: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<(), RuntimeError>> {
        Box::pin(async move {
            let single_line = text.replace(['\r', '\n'], " ");
            let status1 = Command::new("tmux")
                .args(["send-keys", "-t", pane_id, "-l", "--", &single_line])
                .status()
                .await?;
            if !status1.success() {
                error!(pane_id, "tmux.send_keys_literal.failed");
                return Err(RuntimeError::CommandFailed(format!(
                    "tmux send-keys -l failed for `{pane_id}`"
                )));
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
            let status2 = Command::new("tmux")
                .args(["send-keys", "-t", pane_id, "Enter"])
                .status()
                .await?;
            if !status2.success() {
                error!(pane_id, "tmux.send_keys_enter.failed");
                return Err(RuntimeError::CommandFailed(format!(
                    "tmux send-keys Enter failed for `{pane_id}`"
                )));
            }
            debug!(pane_id, bytes = single_line.len(), "tmux.send_keys_two_step.ok");
            Ok(())
        })
    }

    fn capture_pane<'a>(
        &'a self,
        pane_id: &'a str,
        scrollback_lines: usize,
        preserve_ansi: bool,
    ) -> BoxFuture<'a, Result<String, RuntimeError>> {
        Box::pin(async move {
            let start = format!("-{scrollback_lines}");
            let mut args = vec!["capture-pane", "-p"];
            if preserve_ansi {
                args.push("-e");
            }
            args.extend(["-t", pane_id, "-S", &start]);

            let output = Command::new("tmux").args(&args).output().await?;
            if !output.status.success() {
                return Err(RuntimeError::PaneNotFound(pane_id.to_string()));
            }
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        })
    }
}

fn parse_pane_line(line: &str) -> Option<PaneInfo> {
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() < 8 {
        return None;
    }
    Some(PaneInfo {
        session_name: parts[0].to_string(),
        window_index: parts[1].to_string(),
        pane_index: parts[2].to_string(),
        pane_id: parts[3].to_string(),
        pane_pid: parts[4].parse::<i64>().ok(),
        current_command: parts[5].to_string(),
        pane_active: parts[6] == "1",
        pane_in_mode: parts[7] == "1",
    })
}
