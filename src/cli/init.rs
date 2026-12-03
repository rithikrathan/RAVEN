//! `raven init` workspace creation.
//!
//! Creates the `.raven/` project store and a default `config.toml` without
//! overwriting any existing configuration. Database creation belongs to the
//! storage layer and is intentionally not handled here.

// `raven init` dispatch is added by S1-01.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{CONFIG_FILE, ConfigError, RAVEN_DIR, RavenConfig};

/// Directories created beneath `.raven/`.
pub const WORKSPACE_DIRS: [&str; 5] = ["media", "worktrees", "logs", "ipc", "tokens"];

/// Result of ensuring a workspace exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitOutcome {
    /// Project root that owns the `.raven/` store.
    pub root: PathBuf,
    /// Path to `.raven/config.toml`.
    pub config_path: PathBuf,
    /// Whether this call created the config file. Existing files are untouched.
    pub config_created: bool,
    /// Every directory ensured beneath `.raven/`.
    pub directories: Vec<PathBuf>,
}

/// Ensure `.raven/`, its subdirectories, and a default config exist at `root`.
pub fn init_workspace(root: &Path) -> Result<InitOutcome, ConfigError> {
    let raven_dir = root.join(RAVEN_DIR);
    let config_path = raven_dir.join(CONFIG_FILE);

    fs::create_dir_all(&raven_dir).map_err(|source| ConfigError::Io {
        path: raven_dir.clone(),
        source,
    })?;

    let mut directories = Vec::with_capacity(WORKSPACE_DIRS.len());
    for name in WORKSPACE_DIRS {
        let dir = raven_dir.join(name);
        fs::create_dir_all(&dir).map_err(|source| ConfigError::Io {
            path: dir.clone(),
            source,
        })?;
        directories.push(dir);
    }

    let config_created = if config_path.exists() {
        false
    } else {
        RavenConfig::for_root(root).save(&config_path)?;
        true
    };

    restrict_private_dirs(&directories)?;

    Ok(InitOutcome {
        root: root.to_path_buf(),
        config_path,
        config_created,
        directories,
    })
}

/// Restrict `tokens/` and `ipc/` to the owner on unix.
#[cfg(unix)]
fn restrict_private_dirs(directories: &[PathBuf]) -> Result<(), ConfigError> {
    use std::os::unix::fs::PermissionsExt;

    for dir in directories {
        let name = dir.file_name().and_then(|name| name.to_str());
        if matches!(name, Some("tokens" | "ipc")) {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|source| {
                ConfigError::Io {
                    path: dir.clone(),
                    source,
                }
            })?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn restrict_private_dirs(_directories: &[PathBuf]) -> Result<(), ConfigError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn init_creates_all_directories_and_default_config() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join("project");
        fs::create_dir(&root).expect("create project root");

        let outcome = init_workspace(&root).expect("init workspace");

        assert_eq!(outcome.root, root);
        assert_eq!(outcome.config_path, root.join(RAVEN_DIR).join(CONFIG_FILE));
        assert!(outcome.config_created);
        assert_eq!(outcome.directories.len(), WORKSPACE_DIRS.len());

        for name in WORKSPACE_DIRS {
            let path = root.join(RAVEN_DIR).join(name);
            assert!(path.is_dir(), "{name} should be a directory");
            assert!(outcome.directories.contains(&path));
        }

        let config = RavenConfig::load(&outcome.config_path).expect("load written config");
        assert_eq!(config.project.name, "project");
    }

    #[test]
    fn second_init_leaves_existing_config_untouched() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join("project");
        fs::create_dir(&root).expect("create project root");

        let first = init_workspace(&root).expect("first init");
        assert!(first.config_created);

        let sentinel = "# hand-edited sentinel\n";
        fs::write(&first.config_path, sentinel).expect("overwrite config with sentinel");

        let second = init_workspace(&root).expect("second init");
        assert!(!second.config_created);

        let contents = fs::read_to_string(&second.config_path).expect("read config");
        assert_eq!(contents, sentinel, "existing config must not be replaced");
    }

    #[cfg(unix)]
    #[test]
    fn private_directories_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().expect("tempdir");
        let root = dir.path().join("project");
        fs::create_dir(&root).expect("create project root");

        let outcome = init_workspace(&root).expect("init workspace");

        for name in ["tokens", "ipc"] {
            let path = root.join(RAVEN_DIR).join(name);
            assert_eq!(
                fs::metadata(&path).expect("metadata").permissions().mode() & 0o777,
                0o700,
                "{name} should be 0700"
            );
        }
        assert!(outcome.config_path.is_file());
    }
}
