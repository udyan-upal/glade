//! Lazy-loaded directory tree model for Pane [1].

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub path: PathBuf,
    /// Path relative to the opened root using `/` separators (used for matching Git status).
    pub rel_path: String,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    pub git_status: Option<char>,
}

#[derive(Clone, Debug)]
pub struct FileTree {
    pub root: PathBuf,
    pub cursor: usize,
}

impl FileTree {
    /// Open `root` and lazily load its top-level entries (skipping `.git`).
    pub fn open(root: &Path) -> Self {
        Self { root: root.to_path_buf(), cursor: 0 }
    }

    /// Flatten visible nodes into rows for rendering, attaching optional Git badges.
    pub fn visible_rows(&self, _git_statuses: &HashMap<String, char>) -> Vec<TreeRow> {
        Vec::new()
    }

    /// Return the currently selected visible row, if any.
    pub fn selected_row(&self, git_statuses: &HashMap<String, char>) -> Option<TreeRow> {
        let rows = self.visible_rows(git_statuses);
        rows.get(self.cursor).cloned()
    }

    pub fn move_down(&mut self, _git_statuses: &HashMap<String, char>) {}
    pub fn move_up(&mut self) {}
    pub fn page_down(&mut self, _amount: usize, _git_statuses: &HashMap<String, char>) {}
    pub fn page_up(&mut self, _amount: usize) {}

    /// Expand folder at `cursor` (or no-op on file). Returns `true` if tree visibility changed.
    pub fn expand_selected(&mut self, _git_statuses: &HashMap<String, char>) -> bool {
        false
    }

    /// Collapse folder at `cursor`, or jump to parent folder if on a collapsed folder/file.
    pub fn collapse_selected(&mut self, _git_statuses: &HashMap<String, char>) -> bool {
        false
    }

    /// Toggle folder at `index` (used by `Enter` or mouse click). Returns `true` if `index` was a directory.
    pub fn toggle_at(&mut self, _index: usize, _git_statuses: &HashMap<String, char>) -> bool {
        false
    }

    /// Expand ancestors and move cursor to match `rel_path` (when syncing from Git Changes).
    pub fn select_rel_path(&mut self, _rel_path: &str, _git_statuses: &HashMap<String, char>) -> bool {
        false
    }

    /// Reload directory entries from disk while preserving expanded folders and cursor path.
    pub fn refresh(&mut self) {}
}
