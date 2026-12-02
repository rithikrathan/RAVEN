//! Git worktree adapter for isolated assignment execution.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tokio::process::Command;
use tracing::{error, info};

#[derive(Debug, Clone)]
pub struct CreatedWorktree {
    pub path: PathBuf,
    pub branch: String,
    pub base_commit: String,
}

#[derive(Debug, Clone)]
pub struct WorktreeDiff {
    pub changed_files: Vec<String>,
    pub unified_diff: String,
}

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git command failed: {0}")]
    CommandFailed(String),

    #[error("cleanup refused: {0}")]
    CleanupRefused(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub struct GitWorktreeAdapter {
    pub repo_root: PathBuf,
}

impl GitWorktreeAdapter {
    pub fn new(repo_root: impl Into<PathBuf>) -> Self {
        Self {
            repo_root: repo_root.into(),
        }
    }

    pub async fn create_worktree(
        &self,
        ticket_id: i64,
        assignment_id: i64,
        base_ref: Option<&str>,
    ) -> Result<CreatedWorktree, GitError> {
        let base_ref = base_ref.unwrap_or("HEAD");
        let rev_out = Command::new("git")
            .current_dir(&self.repo_root)
            .args(["rev-parse", base_ref])
            .output()
            .await?;
        if !rev_out.status.success() {
            let err = String::from_utf8_lossy(&rev_out.stderr).into_owned();
            error!(ticket_id, assignment_id, base_ref, error = %err, "git.rev_parse.failed");
            return Err(GitError::CommandFailed(err));
        }
        let base_commit = String::from_utf8_lossy(&rev_out.stdout).trim().to_string();

        let branch = format!("raven/t{ticket_id}/a{assignment_id}");
        let path = self
            .repo_root
            .join(".raven")
            .join("worktrees")
            .join(ticket_id.to_string())
            .join(format!("assignment-{assignment_id}"));

        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let path_str = path.to_string_lossy().into_owned();
        let add_out = Command::new("git")
            .current_dir(&self.repo_root)
            .args(["worktree", "add", "-b", &branch, &path_str, &base_commit])
            .output()
            .await?;
        if !add_out.status.success() {
            let err = String::from_utf8_lossy(&add_out.stderr).into_owned();
            error!(ticket_id, assignment_id, branch = %branch, error = %err, "git.worktree_add.failed");
            return Err(GitError::CommandFailed(err));
        }

        info!(ticket_id, assignment_id, branch = %branch, path = %path.display(), "git.worktree_add.ok");
        Ok(CreatedWorktree {
            path,
            branch,
            base_commit,
        })
    }

    pub async fn inspect_diff(
        &self,
        worktree_path: &Path,
        base_commit: &str,
    ) -> Result<WorktreeDiff, GitError> {
        let numstat = Command::new("git")
            .current_dir(worktree_path)
            .args(["diff", "--name-only", base_commit])
            .output()
            .await?;
        let changed_files = String::from_utf8_lossy(&numstat.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();

        let diff_out = Command::new("git")
            .current_dir(worktree_path)
            .args(["diff", base_commit])
            .output()
            .await?;

        Ok(WorktreeDiff {
            changed_files,
            unified_diff: String::from_utf8_lossy(&diff_out.stdout).into_owned(),
        })
    }

    pub async fn detect_overlapping_files(
        &self,
        worktrees: &[(i64, PathBuf, String)],
    ) -> Result<Vec<(String, Vec<i64>)>, GitError> {
        let mut by_file: HashMap<String, Vec<i64>> = HashMap::new();
        for (assignment_id, path, base_commit) in worktrees {
            if !path.exists() {
                continue;
            }
            if let Ok(diff) = self.inspect_diff(path, base_commit).await {
                for f in diff.changed_files {
                    by_file.entry(f).or_default().push(*assignment_id);
                }
            }
        }
        Ok(by_file
            .into_iter()
            .filter(|(_, ids)| ids.len() > 1)
            .collect())
    }

    pub async fn cleanup_worktree(
        &self,
        worktree_path: &Path,
        assignment_status: &str,
        lifecycle_state: &str,
    ) -> Result<(), GitError> {
        if matches!(assignment_status, "running" | "review")
            || matches!(lifecycle_state, "active" | "awaiting_review")
        {
            return Err(GitError::CleanupRefused(format!(
                "assignment `{assignment_status}` / workspace `{lifecycle_state}` is still protected"
            )));
        }

        if worktree_path.exists() {
            let path_str = worktree_path.to_string_lossy().into_owned();
            let out = Command::new("git")
                .current_dir(&self.repo_root)
                .args(["worktree", "remove", &path_str])
                .output()
                .await?;
            if !out.status.success() {
                return Err(GitError::CommandFailed(
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
        }
        Ok(())
    }
}
