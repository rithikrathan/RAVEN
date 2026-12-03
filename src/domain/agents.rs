//! Agent identity, profile, runtime session, and subagent domain types.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTier {
    Light,
    Medium,
    Heavy,
}

impl AgentTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Heavy => "heavy",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "light" => Some(Self::Light),
            "medium" => Some(Self::Medium),
            "heavy" => Some(Self::Heavy),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Available,
    Busy,
    Offline,
    Disabled,
}

impl Availability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Busy => "busy",
            Self::Offline => "offline",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    Starting,
    Idle,
    Working,
    Waiting,
    Stopping,
    Stopped,
    Failed,
    Unknown,
    Disconnected,
}

impl RuntimeState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
            Self::Disconnected => "disconnected",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "starting" => Some(Self::Starting),
            "idle" => Some(Self::Idle),
            "working" => Some(Self::Working),
            "waiting" => Some(Self::Waiting),
            "stopping" => Some(Self::Stopping),
            "stopped" => Some(Self::Stopped),
            "failed" => Some(Self::Failed),
            "unknown" => Some(Self::Unknown),
            "disconnected" => Some(Self::Disconnected),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentProfile {
    pub name: String,
    pub role: String,
    pub tier: AgentTier,
    pub cli_type: String,
    pub requires_approval: bool,
    pub can_notify_peers: bool,
    pub can_create_tickets: bool,
    pub can_manage_worktrees: bool,
    pub prompt_pattern: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub profile_name: Option<String>,
    pub role: String,
    pub tier: AgentTier,
    pub requires_approval: bool,
    pub availability: String,
    pub current_assignment_id: Option<i64>,
    pub auth_token: String,
    pub last_seen_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeSession {
    pub id: String,
    pub agent_id: String,
    pub backend: String,
    pub tmux_session: String,
    pub tmux_window: String,
    pub tmux_pane: String,
    pub tmux_pane_id: String,
    pub tmux_target: String,
    pub pane_pid: Option<i64>,
    pub current_command: Option<String>,
    pub runtime_state: String,
    pub last_state_source: String,
    pub last_activity_at: String,
    pub reconciled_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentNode {
    pub id: String,
    pub parent_agent_id: String,
    pub ticket_id: Option<i64>,
    pub investigation_task_id: Option<i64>,
    pub name: String,
    pub role: String,
    pub status: String,
    pub started_at: String,
    pub ended_at: Option<String>,
}

/// Validates an agent handle (`^[a-zA-Z0-9][a-zA-Z0-9_-]{0,31}$`).
pub fn is_valid_agent_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 32 {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}
