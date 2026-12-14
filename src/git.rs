//! Git CLI engine: repo detection, status, numstat, diffs, staging, and committing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeGroup {
    Staged,
    Unstaged,
    Untracked,
}

impl ChangeGroup {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Staged => "STAGED",
            Self::Unstaged => "UNSTAGED",
            Self::Untracked => "UNTRACKED",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// Repo-relative path using `/` separators (e.g. `src/main.rs`).
    pub path: String,
    /// Display status badge: `'M'`, `'A'`, `'D'`, `'R'`, or `'?'`.
    pub status: char,
    pub group: ChangeGroup,
    pub staged: bool,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitInfo {
    pub hash: String,
    pub subject: String,
}

#[derive(Clone, Debug)]
pub struct GitRepo {
    pub workdir: PathBuf,
    pub branch: String,
    pub last_commit: Option<CommitInfo>,
    pub changes: Vec<ChangedFile>,
    /// Quick lookup of repo-relative path -> highest-priority status char (`M`/`A`/`D`/`?`).
    pub status_by_path: HashMap<String, char>,
}

impl GitRepo {
    /// Detect if `dir` is inside a Git repository and load initial status.
    /// Returns `None` if `dir` is not inside a Git repo (or `git` is unavailable).
    pub fn detect(_dir: &Path) -> Option<Self> {
        None
    }

    /// Reload branch, latest commit, status list, and numstats.
    pub fn refresh(&mut self) {}

    /// Read file contents at `HEAD:<rel_path>` if it exists in HEAD.
    pub fn show_head(&self, _rel_path: &str) -> Option<String> {
        None
    }

    /// Read raw unified diff for `rel_path` (staged or unstaged).
    pub fn unified_diff(&self, _rel_path: &str, _staged: bool) -> String {
        String::new()
    }

    /// Stage a single repo-relative path (`git add -- <path>`).
    pub fn stage(&self, _rel_path: &str) -> Result<(), String> {
        Ok(())
    }

    /// Unstage a single repo-relative path (`git restore --staged -- <path>` or `git rm --cached` on unborn HEAD).
    pub fn unstage(&self, _rel_path: &str) -> Result<(), String> {
        Ok(())
    }

    /// Stage all working-tree changes (`git add -A`).
    pub fn stage_all(&self) -> Result<(), String> {
        Ok(())
    }

    /// Unstage all staged changes (`git reset` / unborn HEAD safe).
    pub fn unstage_all(&self) -> Result<(), String> {
        Ok(())
    }

    /// Commit staged changes, or stage all first if nothing is currently staged.
    /// Returns the new short commit info on success.
    pub fn commit(&self, _message: &str, _stage_all_if_none: bool) -> Result<CommitInfo, String> {
        Err("not implemented".to_string())
    }

    /// Count of staged entries.
    pub fn staged_count(&self) -> usize {
        self.changes.iter().filter(|c| c.staged).count()
    }

    /// Return status badge for a repo-relative path (or `None` if clean).
    pub fn status_for(&self, rel_path: &str) -> Option<char> {
        self.status_by_path.get(rel_path).copied()
    }
}
