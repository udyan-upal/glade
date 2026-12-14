//! Central application state for `repoview`.

use crate::diff_model::{DiffData, FileLoadResult};
use crate::fs_tree::FileTree;
use crate::git::GitRepo;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusPane {
    Files,
    Viewer,
    GitChanges,
}

impl FocusPane {
    pub const fn next(self) -> Self {
        match self {
            Self::Files => Self::Viewer,
            Self::Viewer => Self::GitChanges,
            Self::GitChanges => Self::Files,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Files => Self::GitChanges,
            Self::Viewer => Self::Files,
            Self::GitChanges => Self::Viewer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    File,
    SplitDiff,
    UnifiedDiff,
}

#[derive(Clone, Debug)]
pub struct ViewerDocument {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub content: FileLoadResult,
    pub diff: Option<DiffData>,
    pub mode: ViewMode,
    pub cursor_line: usize,
    pub peek_hunk_id: Option<usize>,
}

pub struct AppState {
    pub root: PathBuf,
    pub focus: FocusPane,
    pub tree: FileTree,
    pub git: Option<GitRepo>,
    pub git_cursor: usize,
    pub viewer: Option<ViewerDocument>,
    pub preferred_diff_mode: ViewMode,
    pub commit_focused: bool,
    pub toast: Option<String>,
}

impl AppState {
    pub fn load(root: PathBuf) -> Self {
        let tree = FileTree::open(&root);
        let git = GitRepo::detect(&root);
        Self {
            root,
            focus: FocusPane::Files,
            tree,
            git,
            git_cursor: 0,
            viewer: None,
            preferred_diff_mode: ViewMode::SplitDiff,
            commit_focused: false,
            toast: None,
        }
    }
}
