//! Configuration loading and validation for `.raven/config.toml`.
//!
//! [`RavenConfig`] mirrors the schema documented in the project plan. Every
//! section and field has a working default so `raven init` can write a usable
//! file without manual editing.

// The CLI and daemon wire these items up in the next stage.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Name of the runtime project store directory.
pub const RAVEN_DIR: &str = ".raven";
/// Name of the project configuration file inside [`RAVEN_DIR`].
pub const CONFIG_FILE: &str = "config.toml";

/// Errors produced while loading, saving, or validating configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The configuration file does not exist at the expected path.
    #[error("configuration file not found: {path}")]
    MissingConfig { path: PathBuf },

    /// A filesystem operation failed.
    #[error("failed to access configuration file {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// The configuration file was not valid TOML or did not match the schema.
    #[error("failed to parse configuration file {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    /// A parsed configuration failed semantic validation.
    #[error("invalid configuration: {message}")]
    Validation { message: String },

    /// The configuration could not be serialized back to TOML.
    #[error("failed to serialize configuration: {0}")]
    Serialize(#[from] toml::ser::Error),
}

impl ConfigError {
    fn validation(field: impl std::fmt::Display, message: impl std::fmt::Display) -> Self {
        Self::Validation {
            message: format!("{field}: {message}"),
        }
    }

    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

/// Root configuration tree for `.raven/config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RavenConfig {
    pub project: ProjectConfig,
    pub server: ServerConfig,
    pub daemon: DaemonConfig,
    pub tmux: TmuxConfig,
    pub media: MediaConfig,
    pub security: SecurityConfig,
}

/// `[project]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    pub name: String,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            name: "raven".to_string(),
        }
    }
}

/// `[server]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub http_host: String,
    pub http_port: u16,
    pub serve_static_dir: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            http_host: "127.0.0.1".to_string(),
            http_port: 7337,
            serve_static_dir: "web/dist".to_string(),
        }
    }
}

/// `[daemon]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonConfig {
    pub pane_poll_interval_ms: u64,
    pub terminal_stream_interval_ms: u64,
    pub dispatcher_poll_interval_ms: u64,
    pub wake_retry_max_attempts: u32,
    pub wake_coalesce_window_ms: u64,
    pub wake_message: String,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            pane_poll_interval_ms: 1000,
            terminal_stream_interval_ms: 250,
            dispatcher_poll_interval_ms: 500,
            wake_retry_max_attempts: 10,
            wake_coalesce_window_ms: 400,
            wake_message: "wakey wakey, check if you got some notifications".to_string(),
        }
    }
}

/// `[tmux]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TmuxConfig {
    pub shell_commands: Vec<String>,
    pub prompt_patterns: Vec<PromptPattern>,
    pub capture_scrollback_lines: u64,
}

impl Default for TmuxConfig {
    fn default() -> Self {
        Self {
            shell_commands: ["bash", "zsh", "fish", "sh"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            prompt_patterns: vec![
                PromptPattern {
                    cli: "opencode".to_string(),
                    regex: r"(?m)^\s*(>|❯)\s*$".to_string(),
                },
                PromptPattern {
                    cli: "claude".to_string(),
                    regex: r"(?m)^\s*(>|❯|Claude.*:)\s*$".to_string(),
                },
                PromptPattern {
                    cli: "agy".to_string(),
                    regex: r"(?m)^\s*(>|❯)\s*$".to_string(),
                },
            ],
            capture_scrollback_lines: 500,
        }
    }
}

/// One ordered CLI prompt heuristic in `[tmux].prompt_patterns`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptPattern {
    pub cli: String,
    pub regex: String,
}

/// `[media]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaConfig {
    pub max_file_bytes: u64,
    pub allowed_extensions: Vec<String>,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            max_file_bytes: 20 * 1024 * 1024,
            allowed_extensions: [
                "png", "jpg", "jpeg", "webp", "gif", "svg", "txt", "log", "json",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        }
    }
}

/// `[security]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    pub redact_keys: Vec<String>,
    pub heavy_roles_require_approval: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            redact_keys: ["token", "secret", "password", "api_key", "authorization"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            heavy_roles_require_approval: true,
        }
    }
}

impl RavenConfig {
    /// Load and validate configuration from an explicit path.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();

        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Err(ConfigError::MissingConfig {
                    path: path.to_path_buf(),
                });
            }
            Err(source) => return Err(ConfigError::io(path, source)),
        };

        let config: Self = toml::from_str(&contents).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        config.validate()?;
        Ok(config)
    }

    /// Load configuration from `<root>/.raven/config.toml`.
    pub fn load_from_root(root: impl AsRef<Path>) -> Result<Self, ConfigError> {
        Self::load(config_path(root.as_ref()))
    }

    /// Write this configuration to an explicit path as pretty TOML.
    ///
    /// Missing parent directories are created.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        let path = path.as_ref();

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| ConfigError::io(parent, source))?;
        }

        let contents = toml::to_string_pretty(self)?;
        fs::write(path, contents).map_err(|source| ConfigError::io(path, source))
    }

    /// Build a default configuration whose project name matches the root
    /// directory name.
    pub fn for_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        let name = root
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("raven")
            .to_string();

        Self {
            project: ProjectConfig { name },
            ..Self::default()
        }
    }

    /// Reject configurations that cannot safely start a daemon.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.project.name.trim().is_empty() {
            return Err(ConfigError::validation("project.name", "must not be empty"));
        }

        if self.server.http_port == 0 {
            return Err(ConfigError::validation(
                "server.http_port",
                "must be greater than zero",
            ));
        }

        if self.daemon.wake_message.trim().is_empty() {
            return Err(ConfigError::validation(
                "daemon.wake_message",
                "must not be empty",
            ));
        }

        check_positive_ms(
            "daemon.pane_poll_interval_ms",
            self.daemon.pane_poll_interval_ms,
        )?;
        check_positive_ms(
            "daemon.terminal_stream_interval_ms",
            self.daemon.terminal_stream_interval_ms,
        )?;
        check_positive_ms(
            "daemon.dispatcher_poll_interval_ms",
            self.daemon.dispatcher_poll_interval_ms,
        )?;
        check_positive_ms(
            "daemon.wake_coalesce_window_ms",
            self.daemon.wake_coalesce_window_ms,
        )?;

        if self.tmux.shell_commands.is_empty() {
            return Err(ConfigError::validation(
                "tmux.shell_commands",
                "must contain at least one shell command",
            ));
        }

        for (index, pattern) in self.tmux.prompt_patterns.iter().enumerate() {
            Regex::new(&pattern.regex).map_err(|source| {
                ConfigError::validation(
                    format!("tmux.prompt_patterns[{index}].regex"),
                    format!("invalid regex for cli '{}': {source}", pattern.cli),
                )
            })?;
        }

        if self.media.allowed_extensions.is_empty() {
            return Err(ConfigError::validation(
                "media.allowed_extensions",
                "must contain at least one extension",
            ));
        }

        Ok(())
    }
}

fn check_positive_ms(field: &str, value: u64) -> Result<(), ConfigError> {
    if value == 0 {
        return Err(ConfigError::validation(field, "must be greater than zero"));
    }
    Ok(())
}

fn config_path(root: &Path) -> PathBuf {
    root.join(RAVEN_DIR).join(CONFIG_FILE)
}

#[cfg(test)]
mod tests;
