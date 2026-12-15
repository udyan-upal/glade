//! Central application state for `glade`.

use crate::diff_model::{DiffData, FileLoadResult, build_diff, is_binary, load_file_preview};
use crate::fs_tree::FileTree;
use crate::git::{ChangeGroup, CommitDetail, CommitSummary, GitRepo};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Maximum number of commits fetched for the History tab.
pub const HISTORY_LIMIT: usize = 100;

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
    /// Rendered Markdown preview (only for `.md` files).
    Preview,
}

/// Which pane [3] tab is active: working-tree Changes or commit History.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RightTab {
    #[default]
    Changes,
    History,
}

/// Whether the History tab is showing the commit list or a commit's detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HistoryView {
    #[default]
    Commits,
    Detail,
}

#[derive(Clone, Debug, Default)]
pub struct HistoryState {
    pub commits: Vec<CommitSummary>,
    pub cursor: usize,
    pub view: HistoryView,
    pub detail: Option<CommitDetail>,
    pub detail_cursor: usize,
    pub loaded: bool,
}

/// Which working-tree slice the Changes tab lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ChangeScope {
    #[default]
    Uncommitted,
    Staged,
    Unstaged,
}

impl ChangeScope {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Uncommitted => "Uncommitted",
            Self::Staged => "Staged",
            Self::Unstaged => "Unstaged",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Uncommitted => Self::Staged,
            Self::Staged => Self::Unstaged,
            Self::Unstaged => Self::Uncommitted,
        }
    }
}

/// Status filter for the Changes tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ChangeFilter {
    #[default]
    All,
    Modified,
    Added,
    Deleted,
    Untracked,
}

impl ChangeFilter {
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All files",
            Self::Modified => "Modified",
            Self::Added => "Added",
            Self::Deleted => "Deleted",
            Self::Untracked => "Untracked",
        }
    }
}

/// What the primary commit button stages when nothing is staged yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CommitMode {
    /// Stage modified/deleted tracked files only (`git add -u`).
    #[default]
    Tracked,
    /// Stage everything, including untracked files (`git add -A`).
    All,
}

impl CommitMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tracked => "Commit Tracked",
            Self::All => "Commit All",
        }
    }
}

/// Inline dropdown currently expanded in Pane [3].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightMenu {
    Scope,
    Filter,
    Stage,
    Push,
    Commit,
}

/// One merged working-tree row (a path may have both staged and unstaged entries).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeRow {
    pub path: String,
    pub status: char,
    /// At least one entry for this path is staged.
    pub staged: bool,
    /// Some but not all changes for this path are staged (e.g. `MM`).
    pub partially_staged: bool,
    pub additions: usize,
    pub deletions: usize,
    /// False for untracked files.
    pub tracked: bool,
}

impl ChangeRow {
    /// Staging action glyph: `+` stages/adds the file, `−` unstages it.
    pub const fn stage_action(&self) -> &'static str {
        if self.staged && !self.partially_staged {
            "−"
        } else {
            "+"
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
    pub right_tab: RightTab,
    pub history: HistoryState,
    /// When `true`, the viewer holds a commit diff and background refresh must not replace it.
    pub viewer_pinned: bool,
    /// Mode to return to when leaving the Markdown preview.
    pub preview_return_mode: Option<ViewMode>,
    // --- Simple file editor ---
    pub editor_active: bool,
    pub editor_dirty: bool,
    pub editor_focused: bool,
    editor_return_mode: Option<ViewMode>,
    // --- Changes tab controls ---
    pub change_scope: ChangeScope,
    pub change_filter: ChangeFilter,
    pub commit_mode: CommitMode,
    pub open_menu: Option<RightMenu>,
    pub commit_expanded: bool,
    pub staged_collapsed: bool,
    pub tracked_collapsed: bool,
    pub untracked_collapsed: bool,
}

impl AppState {
    /// Load initial file tree, optional Git state, and auto-open the first changed file or root file.
    pub fn load(root: PathBuf) -> Self {
        Self::load_internal(root, None)
    }

    /// Load `root` (typically the parent directory of `initial_file`), select `initial_file` in the
    /// file tree, open it in the viewer, and focus Pane [2] (Viewer).
    pub fn load_with_file(root: PathBuf, initial_file: PathBuf) -> Self {
        Self::load_internal(root, Some(initial_file))
    }

    fn load_internal(root: PathBuf, initial_file: Option<PathBuf>) -> Self {
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        let initial_file = initial_file.map(|f| std::fs::canonicalize(&f).unwrap_or(f));
        let tree = FileTree::open(&root);
        let git = GitRepo::detect(&root);
        let initial_focus = if initial_file.is_some() {
            FocusPane::Viewer
        } else {
            FocusPane::Files
        };
        let mut state = Self {
            root,
            focus: initial_focus,
            tree,
            git,
            git_cursor: 0,
            viewer: None,
            preferred_diff_mode: ViewMode::UnifiedDiff,
            commit_focused: false,
            toast: None,
            right_tab: RightTab::Changes,
            history: HistoryState::default(),
            viewer_pinned: false,
            preview_return_mode: None,
            editor_active: false,
            editor_dirty: false,
            editor_focused: false,
            editor_return_mode: None,
            change_scope: ChangeScope::Uncommitted,
            change_filter: ChangeFilter::All,
            commit_mode: CommitMode::Tracked,
            open_menu: None,
            commit_expanded: false,
            staged_collapsed: false,
            tracked_collapsed: false,
            untracked_collapsed: false,
        };
        if let Some(abs_file) = initial_file {
            state.open_initial_file(abs_file);
        } else {
            state.open_initial_document();
        }
        // Load the commit list eagerly so the History tab shows its count at launch.
        if state.git.is_some() {
            state.ensure_history_loaded();
        }
        state
    }

    fn open_initial_file(&mut self, abs_file: PathBuf) {
        let statuses = self.git_statuses_for_tree();
        if let Some(tree_rel) = abs_to_rel(&self.root, &abs_file)
            && self.tree.select_rel_path(&tree_rel, &statuses)
        {
            self.open_selected_tree_item(false);
            return;
        }
        let repo_rel = self.repo_rel_for_abs(&abs_file);
        let display_rel = repo_rel
            .clone()
            .or_else(|| abs_to_rel(&self.root, &abs_file))
            .unwrap_or_else(|| {
                abs_file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| abs_file.to_string_lossy().into_owned())
            });
        if let (Some(git), Some(rel)) = (&self.git, repo_rel.as_deref())
            && let Some(idx) = git.changes.iter().position(|c| c.path == rel)
        {
            self.git_cursor = idx;
        }
        self.open_document(display_rel, abs_file, repo_rel, false, None);
    }

    fn open_initial_document(&mut self) {
        if let Some(git) = &self.git
            && !git.changes.is_empty()
        {
            self.open_git_change(0);
            return;
        }
        let statuses = self.git_statuses_for_tree();
        let rows = self.tree.visible_rows(&statuses);
        if let Some((idx, _)) = rows.iter().enumerate().find(|(_, row)| !row.is_dir) {
            self.tree.cursor = idx;
            self.open_selected_tree_item(false);
        }
    }

    /// Map Git `status_by_path` keys (repo-relative) to tree-relative keys (relative to `self.root`).
    pub fn git_statuses_for_tree(&self) -> HashMap<String, char> {
        let Some(git) = &self.git else {
            return HashMap::new();
        };
        if git.workdir == self.root {
            return git.status_by_path.clone();
        }
        let Ok(prefix) = self.root.strip_prefix(&git.workdir) else {
            return HashMap::new();
        };
        let prefix_str = path_to_slash(prefix);
        if prefix_str.is_empty() {
            return git.status_by_path.clone();
        }
        let prefix_slash = format!("{prefix_str}/");
        git.status_by_path
            .iter()
            .filter_map(|(k, &v)| {
                k.strip_prefix(&prefix_slash)
                    .map(|rest| (rest.to_string(), v))
            })
            .collect()
    }

    /// Merged, scope- and filter-aware rows for the Changes tab (tracked before untracked).
    pub fn change_rows(&self) -> Vec<ChangeRow> {
        let Some(git) = &self.git else {
            return Vec::new();
        };

        let scope = self.change_scope;
        let filter = self.change_filter;
        let mut by_path: HashMap<String, ChangeRow> = HashMap::new();

        for entry in &git.changes {
            let in_scope = match scope {
                ChangeScope::Uncommitted => true,
                ChangeScope::Staged => entry.staged,
                ChangeScope::Unstaged => !entry.staged,
            };
            if !in_scope {
                continue;
            }

            let tracked = entry.group != ChangeGroup::Untracked;
            let row = by_path
                .entry(entry.path.clone())
                .or_insert_with(|| ChangeRow {
                    path: entry.path.clone(),
                    status: entry.status,
                    staged: false,
                    partially_staged: false,
                    additions: 0,
                    deletions: 0,
                    tracked,
                });

            row.status = git.status_for(&entry.path).unwrap_or(entry.status);
            if entry.staged {
                row.staged = true;
            } else {
                row.partially_staged = true;
            }

            match entry.group {
                ChangeGroup::Untracked => {
                    row.additions = row.additions.max(entry.additions);
                }
                ChangeGroup::Unstaged => {
                    // The working-tree diff wins over the staged snapshot.
                    row.additions = entry.additions;
                    row.deletions = entry.deletions;
                }
                ChangeGroup::Staged => {
                    if row.additions == 0 && row.deletions == 0 {
                        row.additions = entry.additions;
                        row.deletions = entry.deletions;
                    }
                }
            }
        }

        let mut rows: Vec<ChangeRow> = by_path
            .into_values()
            .filter(|row| match filter {
                ChangeFilter::All => true,
                ChangeFilter::Modified => matches!(row.status, 'M' | 'R'),
                ChangeFilter::Added => row.status == 'A',
                ChangeFilter::Deleted => row.status == 'D',
                ChangeFilter::Untracked => row.status == '?',
            })
            .collect();

        for row in &mut rows {
            row.partially_staged = row.staged && row.partially_staged;
        }
        let group_rank = |row: &ChangeRow| {
            if row.staged {
                0
            } else if row.tracked {
                1
            } else {
                2
            }
        };
        rows.sort_by(|a, b| {
            group_rank(a)
                .cmp(&group_rank(b))
                .then_with(|| a.path.cmp(&b.path))
        });
        rows
    }

    /// Rows currently visible after collapsing the Staged/Tracked/Untracked groups.
    pub fn visible_change_rows(&self) -> Vec<ChangeRow> {
        self.change_rows()
            .into_iter()
            .filter(|row| {
                if row.staged {
                    !self.staged_collapsed
                } else if row.tracked {
                    !self.tracked_collapsed
                } else {
                    !self.untracked_collapsed
                }
            })
            .collect()
    }

    /// `(staged, tracked, untracked)` counts for the group headers.
    pub fn change_group_counts(&self) -> (usize, usize, usize) {
        let rows = self.change_rows();
        let staged = rows.iter().filter(|row| row.staged).count();
        let tracked = rows.iter().filter(|row| !row.staged && row.tracked).count();
        let untracked = rows
            .iter()
            .filter(|row| !row.staged && !row.tracked)
            .count();
        (staged, tracked, untracked)
    }

    /// Total `+additions`/`-deletions` for the View Diff action.
    pub fn change_totals(&self) -> (usize, usize) {
        self.change_rows()
            .iter()
            .fold((0usize, 0usize), |(add, del), row| {
                (add + row.additions, del + row.deletions)
            })
    }

    pub fn set_change_scope(&mut self, scope: ChangeScope) {
        self.change_scope = scope;
        self.open_menu = None;
        self.git_cursor = 0;
    }

    pub fn set_change_filter(&mut self, filter: ChangeFilter) {
        self.change_filter = filter;
        self.open_menu = None;
        self.git_cursor = 0;
    }

    pub fn set_commit_mode(&mut self, mode: CommitMode) {
        self.commit_mode = mode;
        self.open_menu = None;
    }

    pub fn toggle_menu(&mut self, menu: RightMenu) {
        self.open_menu = match self.open_menu {
            Some(current) if current == menu => None,
            _ => Some(menu),
        };
    }

    pub fn close_menu(&mut self) {
        self.open_menu = None;
    }

    pub fn toggle_commit_expanded(&mut self) {
        self.commit_expanded = !self.commit_expanded;
    }

    pub fn toggle_group_collapsed(&mut self, tracked: bool) {
        if tracked {
            self.tracked_collapsed = !self.tracked_collapsed;
        } else {
            self.untracked_collapsed = !self.untracked_collapsed;
        }
        self.fix_cursor();
    }

    pub fn toggle_staged_collapsed(&mut self) {
        self.staged_collapsed = !self.staged_collapsed;
        self.fix_cursor();
    }

    /// Stage or unstage every row in the Tracked/Untracked group.
    pub fn set_group_staged(&mut self, tracked: bool, stage: bool) {
        let paths: Vec<String> = self
            .change_rows()
            .into_iter()
            .filter(|row| row.tracked == tracked)
            .filter(|row| {
                if stage {
                    !row.staged || row.partially_staged
                } else {
                    row.staged
                }
            })
            .map(|row| row.path)
            .collect();
        if paths.is_empty() {
            return;
        }

        let result = {
            let Some(git) = &self.git else {
                return;
            };
            let mut error = None;
            for path in &paths {
                let step = if stage {
                    git.stage(path)
                } else {
                    git.unstage(path)
                };
                if let Err(err) = step {
                    error = Some(err);
                    break;
                }
            }
            error
        };

        match result {
            None => {
                self.refresh_git_and_viewer();
                self.toast = Some(if stage {
                    format!(
                        "staged {} {} files",
                        paths.len(),
                        if tracked { "tracked" } else { "untracked" }
                    )
                } else {
                    format!("unstaged {} files", paths.len())
                });
            }
            Some(err) => self.toast = Some(format!("git error: {err}")),
        }
    }

    /// Stage or unstage a whole group by toggling based on its current state.
    pub fn toggle_group_staged(&mut self, tracked: bool) {
        let rows: Vec<ChangeRow> = self
            .change_rows()
            .into_iter()
            .filter(|row| row.tracked == tracked)
            .collect();
        if rows.is_empty() {
            return;
        }
        let all_staged = rows.iter().all(|row| row.staged && !row.partially_staged);
        self.set_group_staged(tracked, !all_staged);
    }

    /// Show every file in the current scope as one unified diff in Pane [2].
    pub fn open_all_diff(&mut self) {
        if self.editor_dirty {
            self.toast = Some("Unsaved changes — click Save first".to_string());
            return;
        }
        let Some(git) = &self.git else {
            return;
        };
        let scope = match self.change_scope {
            ChangeScope::Uncommitted => crate::git::DiffScope::Uncommitted,
            ChangeScope::Staged => crate::git::DiffScope::Staged,
            ChangeScope::Unstaged => crate::git::DiffScope::Unstaged,
        };
        let label = match self.change_scope {
            ChangeScope::Uncommitted => "Uncommitted Changes",
            ChangeScope::Staged => "Staged Changes",
            ChangeScope::Unstaged => "Unstaged Changes",
        };
        let diff = git.combined_diff(scope);
        let content = if diff.trim().is_empty() {
            format!("No {label}.")
        } else {
            diff
        };
        self.viewer = Some(ViewerDocument {
            rel_path: label.to_string(),
            abs_path: git.workdir.clone(),
            content: FileLoadResult::Text(content),
            diff: None,
            mode: ViewMode::File,
            cursor_line: 1,
            peek_hunk_id: None,
        });
        self.viewer_pinned = true;
        self.preview_return_mode = None;
    }

    /// Push the current branch (publishing to `origin` when no upstream exists).
    pub fn push(&mut self, set_upstream: bool) {
        let result = {
            let Some(git) = &self.git else {
                return;
            };
            git.push(set_upstream || git.upstream.is_none())
        };
        self.open_menu = None;
        match result {
            Ok(()) => {
                self.refresh_git_and_viewer();
                self.toast = Some("pushed".to_string());
            }
            Err(err) => self.toast = Some(format!("push failed: {err}")),
        }
    }

    /// Soft-reset the latest commit back into the index.
    pub fn undo_last_commit(&mut self) {
        let result = {
            let Some(git) = &self.git else {
                return;
            };
            git.undo_last_commit()
        };
        match result {
            Ok(()) => {
                self.refresh_all();
                self.toast = Some("undid last commit".to_string());
            }
            Err(err) => self.toast = Some(format!("undo failed: {err}")),
        }
    }

    fn selected_change_path(&self) -> Option<String> {
        self.visible_change_rows()
            .get(self.git_cursor)
            .map(|row| row.path.clone())
    }

    fn fix_cursor(&mut self) {
        let len = self.visible_change_rows().len();
        if len == 0 {
            self.git_cursor = 0;
        } else if self.git_cursor >= len {
            self.git_cursor = len - 1;
        }
    }

    /// Open or toggle the currently selected row in Pane [1] (Files).
    pub fn open_selected_tree_item(&mut self, force_diff: bool) {
        let statuses = self.git_statuses_for_tree();
        let Some(row) = self.tree.selected_row(&statuses) else {
            return;
        };
        if row.is_dir {
            self.tree.toggle_at(self.tree.cursor, &statuses);
            return;
        }
        if self.editor_dirty {
            self.toast = Some("Unsaved changes — click Save first".to_string());
            return;
        }
        let repo_rel = self.repo_rel_for_abs(&row.path);
        let display_rel = repo_rel.clone().unwrap_or_else(|| row.rel_path.clone());
        if let (Some(git), Some(rel)) = (&self.git, repo_rel.as_deref())
            && let Some(idx) = git.changes.iter().position(|c| c.path == rel)
        {
            self.git_cursor = idx;
        }
        self.open_document(display_rel, row.path, repo_rel, force_diff, None);
    }

    /// Open the changed file at `idx` in Pane [3] (Git Changes) and sync selection in Pane [1].
    pub fn open_git_change(&mut self, idx: usize) {
        if self.editor_dirty {
            self.toast = Some("Unsaved changes — click Save first".to_string());
            return;
        }
        let Some(git) = &self.git else {
            return;
        };
        let Some(row) = self.visible_change_rows().get(idx).cloned() else {
            return;
        };
        self.git_cursor = idx;
        let repo_rel = row.path.clone();
        let abs_path = git.workdir.join(&repo_rel);
        let statuses = self.git_statuses_for_tree();
        if let Some(tree_rel) = abs_to_rel(&self.root, &abs_path) {
            self.tree.select_rel_path(&tree_rel, &statuses);
        }
        self.open_document(repo_rel.clone(), abs_path, Some(repo_rel), true, None);
    }

    /// Move `git_cursor` by `delta` (clamped to the visible Changes rows).
    pub fn move_git_cursor(&mut self, delta: isize) {
        let len = self.visible_change_rows().len();
        if len == 0 {
            self.git_cursor = 0;
            return;
        }
        let max = len - 1;
        let next = if delta >= 0 {
            self.git_cursor.saturating_add(delta as usize).min(max)
        } else {
            self.git_cursor.saturating_sub(delta.unsigned_abs())
        };
        self.git_cursor = next;
    }

    /// Switch pane [3] to `tab`. Selecting History lazily loads commits.
    pub fn set_right_tab(&mut self, tab: RightTab) {
        self.right_tab = tab;
        self.open_menu = None;
        if tab == RightTab::History {
            // Re-fetch on every activation so commits made while another tab was
            // active (or in another terminal) show up immediately.
            if self.history.loaded {
                self.reload_history();
            } else {
                self.ensure_history_loaded();
            }
        }
    }

    /// Flip pane [3] between Changes and History.
    pub fn toggle_right_tab(&mut self) {
        let next = match self.right_tab {
            RightTab::Changes => RightTab::History,
            RightTab::History => RightTab::Changes,
        };
        self.set_right_tab(next);
    }

    /// Load up to `HISTORY_LIMIT` commits once. Safe when no Git repo is available.
    pub fn ensure_history_loaded(&mut self) {
        if self.history.loaded {
            return;
        }
        let commits = self
            .git
            .as_ref()
            .map(|git| git.history(HISTORY_LIMIT))
            .unwrap_or_default();
        self.history.commits = commits;
        self.history.cursor = self
            .history
            .cursor
            .min(self.history.commits.len().saturating_sub(1));
        self.history.loaded = true;
    }

    /// Move the History cursor by `delta`: commits list in `Commits` view, file list in `Detail`.
    pub fn move_history_cursor(&mut self, delta: isize) {
        match self.history.view {
            HistoryView::Commits => {
                let len = self.history.commits.len();
                self.history.cursor = move_index(self.history.cursor, delta, len);
            }
            HistoryView::Detail => {
                let len = self
                    .history
                    .detail
                    .as_ref()
                    .map(|detail| detail.files.len())
                    .unwrap_or(0);
                self.history.detail_cursor = move_index(self.history.detail_cursor, delta, len);
            }
        }
    }

    /// Open the commit at `idx` in the History list and show its first changed file in the viewer.
    pub fn open_history_commit(&mut self, idx: usize) -> bool {
        if self.editor_dirty {
            self.toast = Some("Unsaved changes — click Save first".to_string());
            return false;
        }
        if self.history.commits.is_empty() {
            return false;
        }
        let idx = idx.min(self.history.commits.len() - 1);
        let summary = self.history.commits[idx].clone();
        self.history.cursor = idx;

        let detail = self
            .git
            .as_ref()
            .and_then(|git| git.commit_detail(&summary.hash));
        let Some(detail) = detail else {
            self.toast = Some(format!("failed to load commit {}", summary.short_hash));
            return false;
        };

        let short = detail.summary.short_hash.clone();
        let has_files = !detail.files.is_empty();
        self.history.detail = Some(detail);
        self.history.detail_cursor = 0;
        self.history.view = HistoryView::Detail;

        if has_files {
            self.open_history_file(0);
        } else {
            self.toast = Some(format!("{short} has no changed files"));
        }
        true
    }

    /// Show the file at `idx` from the open commit detail as a parent -> commit diff.
    pub fn open_history_file(&mut self, idx: usize) -> bool {
        if self.editor_dirty {
            self.toast = Some("Unsaved changes — click Save first".to_string());
            return false;
        }
        let Some(detail) = self.history.detail.as_ref() else {
            return false;
        };
        if detail.files.is_empty() {
            return false;
        }
        let idx = idx.min(detail.files.len() - 1);
        self.history.detail_cursor = idx;

        let file = detail.files[idx].clone();
        let commit_hash = detail.summary.hash.clone();
        let commit_short = detail.summary.short_hash.clone();
        let parent = detail.parent.clone();
        let parent_short = parent
            .as_deref()
            .map(|hash| hash.chars().take(7).collect::<String>())
            .unwrap_or_else(|| "root".to_string());

        let Some(git) = self.git.as_ref() else {
            return false;
        };
        let old_text = parent
            .as_deref()
            .and_then(|rev| git.show_blob(rev, &file.path))
            .unwrap_or_default();
        let new_text = git.show_blob(&commit_hash, &file.path).unwrap_or_default();
        let abs_path = git.workdir.join(&file.path);

        if is_binary(old_text.as_bytes()) || is_binary(new_text.as_bytes()) {
            self.viewer = Some(ViewerDocument {
                rel_path: file.path.clone(),
                abs_path,
                content: FileLoadResult::Binary { size: 0 },
                diff: None,
                mode: ViewMode::File,
                cursor_line: 1,
                peek_hunk_id: None,
            });
            self.viewer_pinned = true;
            self.toast = Some(format!("{} is binary", file.path));
            return true;
        }

        let diff = build_diff(
            &old_text,
            &new_text,
            format!("{} ({})", file.path, parent_short),
            format!("{} ({})", file.path, commit_short),
        );
        let mode = match self.preferred_diff_mode {
            ViewMode::SplitDiff => ViewMode::SplitDiff,
            ViewMode::UnifiedDiff => ViewMode::UnifiedDiff,
            ViewMode::File | ViewMode::Preview => ViewMode::SplitDiff,
        };

        self.viewer = Some(ViewerDocument {
            rel_path: file.path.clone(),
            abs_path,
            content: FileLoadResult::Text(new_text),
            diff: Some(diff),
            mode,
            cursor_line: 1,
            peek_hunk_id: None,
        });
        self.viewer_pinned = true;
        true
    }

    /// Leave a commit detail and return to the commit list.
    pub fn history_back(&mut self) {
        if self.history.view == HistoryView::Detail {
            self.history.view = HistoryView::Commits;
            self.history.detail = None;
            self.history.detail_cursor = 0;
        }
    }

    /// Whether the currently open viewer document can be edited as plain text.
    pub fn can_edit_current(&self) -> bool {
        !self.viewer_pinned
            && self.viewer.as_ref().is_some_and(|doc| {
                matches!(doc.content, FileLoadResult::Text(_)) && !doc.abs_path.is_dir()
            })
    }

    /// Enter the simple file editor for the current text document.
    pub fn start_editing(&mut self) -> bool {
        if !self.can_edit_current() {
            self.toast = Some("This file cannot be edited".to_string());
            return false;
        }
        if let Some(doc) = self.viewer.as_mut() {
            if !self.editor_active {
                self.editor_return_mode = Some(doc.mode);
            }
            doc.mode = ViewMode::File;
            doc.peek_hunk_id = None;
        }
        self.preview_return_mode = None;
        self.editor_active = true;
        self.editor_dirty = false;
        self.editor_focused = true;
        self.focus = FocusPane::Viewer;
        true
    }

    /// Save the editor buffer to disk. Only called from the explicit Save button.
    pub fn save_editor(&mut self, text: &str) -> bool {
        let Some(doc) = self.viewer.as_ref() else {
            return false;
        };
        if !matches!(doc.content, FileLoadResult::Text(_)) || doc.abs_path.is_dir() {
            self.toast = Some("This file cannot be edited".to_string());
            return false;
        }
        let abs_path = doc.abs_path.clone();
        let rel_path = doc.rel_path.clone();
        if let Err(err) = std::fs::write(&abs_path, text) {
            self.toast = Some(format!("save failed: {err}"));
            return false;
        }
        self.editor_dirty = false;
        self.refresh_git_and_viewer();
        // Recompute the viewer document/diff from the saved working file so header stats
        // and the diff view stay in sync immediately while edit mode is still active.
        if let Some(existing) = self.viewer.clone() {
            let repo_rel = self.repo_rel_for_abs(&existing.abs_path);
            self.open_document(
                existing.rel_path,
                existing.abs_path,
                repo_rel,
                false,
                Some((existing.mode, existing.cursor_line, existing.peek_hunk_id)),
            );
        }
        self.toast = Some(format!("saved {rel_path}"));
        true
    }

    /// Leave edit mode without saving, discarding any unsaved draft and restoring the
    /// previous non-edit view mode.
    pub fn exit_editing(&mut self) {
        let had_dirty = self.editor_dirty;
        let return_mode = self.editor_return_mode.take().unwrap_or(ViewMode::File);
        self.editor_active = false;
        self.editor_focused = false;
        self.editor_dirty = false;
        if let Some(doc) = self.viewer.as_mut() {
            let has_text = matches!(doc.content, FileLoadResult::Text(_));
            let has_diff = doc.diff.is_some();
            let restore = match return_mode {
                ViewMode::Preview => is_markdown_path(&doc.rel_path) && has_text,
                ViewMode::SplitDiff | ViewMode::UnifiedDiff => has_diff,
                ViewMode::File => true,
            };
            doc.mode = if restore { return_mode } else { ViewMode::File };
            doc.peek_hunk_id = None;
        }
        self.toast = had_dirty.then(|| "edit cancelled — changes discarded".to_string());
        self.refresh_git_and_viewer();
    }

    /// Explicitly switch viewer mode. Shows a toast if a mode is unavailable for the file.
    pub fn set_view_mode(&mut self, mode: ViewMode) {
        let Some(doc) = self.viewer.as_ref() else {
            self.toast = Some("No file selected".to_string());
            return;
        };
        if self.editor_dirty {
            self.toast = Some("Unsaved changes — click Save first".to_string());
            return;
        }
        if self.editor_active {
            self.editor_active = false;
            self.editor_focused = false;
            self.editor_dirty = false;
            self.editor_return_mode = None;
        }
        let is_markdown = is_markdown_path(&doc.rel_path);
        let has_text = matches!(doc.content, FileLoadResult::Text(_));
        let has_diff = doc.diff.is_some();
        let current_mode = doc.mode;

        if mode == ViewMode::Preview {
            if !is_markdown || !has_text {
                self.toast = Some("Preview is only available for Markdown files".to_string());
                return;
            }
            if current_mode == ViewMode::Preview {
                // Clicking the eye again (or pressing p) returns to the previous view.
                let restore = self.preview_return_mode.take().unwrap_or(ViewMode::File);
                let restore = if matches!(restore, ViewMode::SplitDiff | ViewMode::UnifiedDiff)
                    && !has_diff
                {
                    ViewMode::File
                } else {
                    restore
                };
                if let Some(doc) = self.viewer.as_mut() {
                    doc.mode = restore;
                    doc.peek_hunk_id = None;
                }
                return;
            }
            self.preview_return_mode = Some(current_mode);
            if let Some(doc) = self.viewer.as_mut() {
                doc.mode = ViewMode::Preview;
                doc.peek_hunk_id = None;
            }
            return;
        }

        if matches!(mode, ViewMode::SplitDiff | ViewMode::UnifiedDiff) && !has_diff {
            self.toast = Some("No uncommitted changes for this file".to_string());
            return;
        }

        self.preview_return_mode = None;
        if let Some(doc) = self.viewer.as_mut() {
            doc.mode = mode;
            doc.peek_hunk_id = None;
        }
        if matches!(mode, ViewMode::SplitDiff | ViewMode::UnifiedDiff) {
            self.preferred_diff_mode = mode;
        }
    }

    /// Cycle viewer mode: `SplitDiff -> UnifiedDiff -> File -> SplitDiff`.
    pub fn cycle_view_mode(&mut self) {
        if self.editor_dirty {
            self.toast = Some("Unsaved changes — click Save first".to_string());
            return;
        }
        let Some(doc) = &self.viewer else {
            self.toast = Some("No file selected".to_string());
            return;
        };
        if doc.mode == ViewMode::Preview {
            let next = if doc.diff.is_some() {
                ViewMode::SplitDiff
            } else {
                ViewMode::File
            };
            self.set_view_mode(next);
            return;
        }
        if doc.diff.is_none() {
            self.toast = Some("No uncommitted changes for this file".to_string());
            return;
        }
        let next = match doc.mode {
            ViewMode::SplitDiff => ViewMode::UnifiedDiff,
            ViewMode::UnifiedDiff => ViewMode::File,
            ViewMode::File => ViewMode::SplitDiff,
            ViewMode::Preview => ViewMode::File,
        };
        self.set_view_mode(next);
    }

    /// Toggle inline Git Change Peek for `hunk_id`, or close peek when `None` or already open for `hunk_id`.
    pub fn toggle_peek_hunk(&mut self, hunk_id: Option<usize>) {
        let Some(doc) = &mut self.viewer else {
            return;
        };
        doc.peek_hunk_id = match (doc.peek_hunk_id, hunk_id) {
            (Some(current), Some(id)) if current == id => None,
            (_, next) => next,
        };
    }

    /// Toggle inline peek for the hunk at `cursor_line` or the first hunk in File view.
    pub fn toggle_peek_first_hunk(&mut self) {
        let Some(doc) = &mut self.viewer else {
            return;
        };
        if doc.mode != ViewMode::File {
            return;
        }
        if doc.peek_hunk_id.is_some() {
            doc.peek_hunk_id = None;
            return;
        }
        let Some(diff) = &doc.diff else {
            self.toast = Some("No changes to peek".to_string());
            return;
        };
        let target = diff
            .file_lines
            .iter()
            .find(|line| line.line_no == doc.cursor_line && line.hunk_id.is_some())
            .and_then(|line| line.hunk_id)
            .or_else(|| diff.hunks.first().map(|h| h.id));
        if let Some(id) = target {
            doc.peek_hunk_id = Some(id);
        } else {
            self.toast = Some("No hunks in this file".to_string());
        }
    }

    /// Stage or unstage the currently selected entry in Pane [3].
    pub fn toggle_stage_selected(&mut self) {
        let Some(row) = self.visible_change_rows().get(self.git_cursor).cloned() else {
            return;
        };
        let stage = row.partially_staged || !row.staged;
        self.set_staged_path(&row.path, stage);
    }

    /// Toggle staged state for `path` (stages if unstaged/untracked entries exist, else unstages).
    pub fn toggle_stage_path(&mut self, path: &str) {
        let Some(git) = &self.git else {
            return;
        };
        let has_unstaged = git.changes.iter().any(|c| c.path == path && !c.staged);
        let has_staged = git.changes.iter().any(|c| c.path == path && c.staged);
        let stage = if has_unstaged { true } else { !has_staged };
        self.set_staged_path(path, stage);
    }

    /// Explicitly stage (`stage == true`) or unstage (`stage == false`) `path`.
    pub fn set_staged_path(&mut self, path: &str, stage: bool) {
        let result = {
            let Some(git) = &self.git else {
                return;
            };
            if stage {
                git.stage(path)
            } else {
                git.unstage(path)
            }
        };
        match result {
            Ok(()) => {
                self.refresh_git_and_viewer();
                self.toast = Some(if stage {
                    format!("staged {path}")
                } else {
                    format!("unstaged {path}")
                });
            }
            Err(err) => {
                self.toast = Some(format!("git error: {err}"));
            }
        }
    }

    /// Stage all working tree changes (`git add -A`).
    pub fn stage_all(&mut self) {
        self.open_menu = None;
        let result = {
            let Some(git) = &self.git else {
                return;
            };
            git.stage_all()
        };
        match result {
            Ok(()) => {
                self.refresh_git_and_viewer();
                self.toast = Some("staged all changes".to_string());
            }
            Err(err) => {
                self.toast = Some(format!("stage all failed: {err}"));
            }
        }
    }

    /// Unstage all staged changes.
    pub fn unstage_all(&mut self) {
        self.open_menu = None;
        let result = {
            let Some(git) = &self.git else {
                return;
            };
            git.unstage_all()
        };
        match result {
            Ok(()) => {
                self.refresh_git_and_viewer();
                self.toast = Some("unstaged all changes".to_string());
            }
            Err(err) => {
                self.toast = Some(format!("unstage all failed: {err}"));
            }
        }
    }

    /// Execute `git commit` (staging all automatically when nothing is staged yet).
    pub fn commit(&mut self, message: &str) -> Result<String, String> {
        let commit_res = {
            let Some(git) = &self.git else {
                return Err("Not a git repository".to_string());
            };
            let mode = self.commit_mode;
            if git.staged_count() == 0 {
                match mode {
                    CommitMode::Tracked => {
                        if !git
                            .changes
                            .iter()
                            .any(|change| change.group != ChangeGroup::Untracked)
                        {
                            return Err("No tracked changes to commit".to_string());
                        }
                        git.stage_tracked()?;
                    }
                    CommitMode::All => git.stage_all()?,
                }
            }
            git.commit(message, false)
        };
        match commit_res {
            Ok(info) => {
                let msg = format!("committed {} {}", info.hash, info.subject);
                self.refresh_all();
                self.toast = Some(msg.clone());
                Ok(msg)
            }
            Err(err) => {
                self.toast = Some(format!("commit failed: {err}"));
                Err(err)
            }
        }
    }

    /// Refresh file tree, Git status, and reload the currently open viewer document.
    pub fn refresh_all(&mut self) {
        let combined_diff_open = self
            .viewer
            .as_ref()
            .is_some_and(|doc| doc.abs_path.is_dir());
        self.tree.refresh();
        self.refresh_git_and_viewer();
        // Keep the History tab count current even when it is not the active tab.
        self.reload_history();
        if combined_diff_open {
            self.open_all_diff();
        }
        self.toast = Some("refreshed".to_string());
    }

    /// Quietly refresh file tree, Git status, and active viewer document for background polling.
    /// Returns `true` if any visible data changed and the UI should re-render.
    pub fn auto_refresh(&mut self) -> bool {
        let prev_statuses = self.git_statuses_for_tree();
        let prev_rows = self.tree.visible_rows(&prev_statuses);
        let prev_tree_cursor = self.tree.cursor;
        let prev_git_cursor = self.git_cursor;
        let prev_head = self.current_head();
        let prev_git = self.git.as_ref().map(|g| {
            (
                g.workdir.clone(),
                g.branch.clone(),
                g.last_commit.clone(),
                g.changes.clone(),
            )
        });
        let prev_viewer = self.viewer.clone();
        let prev_history_hashes = self.history_hashes();

        self.tree.refresh();
        self.refresh_git_and_viewer();

        // An external commit moved HEAD: keep the History list (and its tab count) in sync.
        if prev_head != self.current_head() && self.history.loaded {
            self.reload_history();
        }

        let next_statuses = self.git_statuses_for_tree();
        let next_rows = self.tree.visible_rows(&next_statuses);
        let next_git = self.git.as_ref().map(|g| {
            (
                g.workdir.clone(),
                g.branch.clone(),
                g.last_commit.clone(),
                g.changes.clone(),
            )
        });

        prev_rows != next_rows
            || prev_tree_cursor != self.tree.cursor
            || prev_git_cursor != self.git_cursor
            || prev_git != next_git
            || prev_viewer != self.viewer
            || prev_history_hashes != self.history_hashes()
    }

    /// Short hash of the current HEAD, if the directory is a Git repo with a commit.
    fn current_head(&self) -> Option<String> {
        self.git
            .as_ref()
            .and_then(|git| git.last_commit.as_ref().map(|commit| commit.hash.clone()))
    }

    /// Commit hashes currently rendered by the History tab (for change detection).
    fn history_hashes(&self) -> Vec<String> {
        self.history
            .commits
            .iter()
            .map(|commit| commit.hash.clone())
            .collect()
    }

    fn refresh_git_and_viewer(&mut self) {
        if self.git.is_none() {
            self.git = GitRepo::detect(&self.root);
        }
        let prev_path = self.selected_change_path();
        if let Some(git) = &mut self.git {
            git.refresh();
        }
        let rows = self.visible_change_rows();
        if rows.is_empty() {
            self.git_cursor = 0;
        } else if let Some(prev) = prev_path
            && let Some(idx) = rows.iter().position(|row| row.path == prev)
        {
            self.git_cursor = idx;
        } else {
            self.git_cursor = self.git_cursor.min(rows.len() - 1);
        }
        // A repo detected after launch still gets a History count without opening the tab.
        if self.git.is_some() && !self.history.loaded {
            self.ensure_history_loaded();
        }
        self.reload_viewer();
    }

    fn reload_viewer(&mut self) {
        // A pinned viewer shows a commit diff; background refresh must not replace it.
        // Never overwrite the live editor buffer during a refresh.
        if self.viewer_pinned || self.editor_active || self.editor_dirty || self.editor_focused {
            return;
        }
        let Some(existing) = self.viewer.clone() else {
            return;
        };
        let repo_rel = self.repo_rel_for_abs(&existing.abs_path);
        let has_git_status = repo_rel
            .as_deref()
            .and_then(|rel| self.git.as_ref().and_then(|g| g.status_for(rel)))
            .is_some();
        if !existing.abs_path.exists() && !has_git_status {
            self.viewer = None;
            return;
        }
        self.open_document(
            existing.rel_path,
            existing.abs_path,
            repo_rel,
            false,
            Some((existing.mode, existing.cursor_line, existing.peek_hunk_id)),
        );
    }

    /// Reload the History tab, preserving the selected commit by hash and the open detail.
    fn reload_history(&mut self) {
        let prev_cursor = self.history.cursor;
        let in_detail = self.history.view == HistoryView::Detail;
        let selected_hash = if in_detail {
            self.history
                .detail
                .as_ref()
                .map(|detail| detail.summary.hash.clone())
                .or_else(|| {
                    self.history
                        .commits
                        .get(prev_cursor)
                        .map(|c| c.hash.clone())
                })
        } else {
            self.history
                .commits
                .get(prev_cursor)
                .map(|c| c.hash.clone())
        };

        let commits = self
            .git
            .as_ref()
            .map(|git| git.history(HISTORY_LIMIT))
            .unwrap_or_default();
        self.history.commits = commits;
        self.history.loaded = true;

        let fallback = prev_cursor.min(self.history.commits.len().saturating_sub(1));
        self.history.cursor = selected_hash
            .as_deref()
            .and_then(|hash| self.history.commits.iter().position(|c| c.hash == hash))
            .unwrap_or(fallback);

        if !in_detail {
            return;
        }

        // Re-fetch the detail in place without touching the viewer.
        let hash = self
            .history
            .commits
            .get(self.history.cursor)
            .map(|c| c.hash.clone());
        let detail = hash
            .as_deref()
            .and_then(|hash| self.git.as_ref().and_then(|git| git.commit_detail(hash)));

        match detail {
            Some(detail) => {
                self.history.detail_cursor = self
                    .history
                    .detail_cursor
                    .min(detail.files.len().saturating_sub(1));
                self.history.detail = Some(detail);
            }
            None => {
                self.history.view = HistoryView::Commits;
                self.history.detail = None;
                self.history.detail_cursor = 0;
            }
        }
    }

    fn open_document(
        &mut self,
        rel_path: String,
        abs_path: PathBuf,
        repo_rel: Option<String>,
        force_diff: bool,
        preserve: Option<(ViewMode, usize, Option<usize>)>,
    ) {
        // Any normal file/change open releases a commit-diff pin.
        self.viewer_pinned = false;
        if preserve.is_none() {
            self.preview_return_mode = None;
            self.editor_active = false;
            self.editor_dirty = false;
            self.editor_focused = false;
            self.editor_return_mode = None;
        }
        let status = repo_rel
            .as_deref()
            .and_then(|rel| self.git.as_ref().and_then(|g| g.status_for(rel)));

        let mut content = load_file_preview(&abs_path);
        let mut diff: Option<DiffData> = None;

        if let (Some(git), Some(rel)) = (&self.git, repo_rel.as_deref()) {
            let has_changes = status.is_some() || force_diff;
            if has_changes {
                let head_text = git.show_head(rel);
                if !abs_path.exists() && status == Some('D') {
                    if let Some(old_text) = head_text {
                        content = FileLoadResult::Text(String::new());
                        diff = Some(build_diff(
                            &old_text,
                            "",
                            format!("{rel_path} (HEAD)"),
                            format!("{rel_path} (Deleted)"),
                        ));
                    }
                } else if let FileLoadResult::Text(ref working_text) = content {
                    let old_text = head_text.unwrap_or_default();
                    if !is_binary(old_text.as_bytes()) {
                        let computed = build_diff(
                            &old_text,
                            working_text,
                            format!("{rel_path} (HEAD)"),
                            format!("{rel_path} (Working)"),
                        );
                        if status.is_some() || computed.additions > 0 || computed.deletions > 0 {
                            diff = Some(computed);
                        }
                    }
                }
            }
        }

        let effective_diff_mode = match self.preferred_diff_mode {
            ViewMode::SplitDiff | ViewMode::UnifiedDiff => self.preferred_diff_mode,
            ViewMode::File | ViewMode::Preview => ViewMode::SplitDiff,
        };

        let (mode, cursor_line, peek_hunk_id) = match preserve {
            Some((prev_mode, prev_line, prev_peek)) => {
                let next_mode = if prev_mode == ViewMode::Preview
                    && is_markdown_path(&rel_path)
                    && matches!(content, FileLoadResult::Text(_))
                {
                    ViewMode::Preview
                } else if diff.is_some() {
                    prev_mode
                } else {
                    ViewMode::File
                };
                let valid_peek = prev_peek.filter(|id| {
                    diff.as_ref()
                        .is_some_and(|d| d.hunks.iter().any(|h| h.id == *id))
                });
                (next_mode, prev_line, valid_peek)
            }
            None => {
                let next_mode = if diff.is_some() {
                    effective_diff_mode
                } else {
                    ViewMode::File
                };
                (next_mode, 1, None)
            }
        };

        self.viewer = Some(ViewerDocument {
            rel_path,
            abs_path,
            content,
            diff,
            mode,
            cursor_line,
            peek_hunk_id,
        });
    }

    fn repo_rel_for_abs(&self, abs: &Path) -> Option<String> {
        let git = self.git.as_ref()?;
        abs_to_rel(&git.workdir, abs)
    }
}

/// Whether a repository-relative path is a Markdown document (`.md`).
pub fn is_markdown_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}

fn abs_to_rel(base: &Path, abs: &Path) -> Option<String> {
    let rel = abs.strip_prefix(base).ok()?;
    let s = path_to_slash(rel);
    if s.is_empty() { None } else { Some(s) }
}

fn path_to_slash(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(os) => Some(os.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Move `cursor` by `delta` inside a list of `len` items, clamped to the valid range.
fn move_index(cursor: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let max = len - 1;
    if delta >= 0 {
        cursor.saturating_add(delta as usize).min(max)
    } else {
        cursor.saturating_sub(delta.unsigned_abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("glade_app_test_{name}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn focus_pane_cycles_forward_and_backward() {
        assert_eq!(FocusPane::Files.next(), FocusPane::Viewer);
        assert_eq!(FocusPane::Viewer.next(), FocusPane::GitChanges);
        assert_eq!(FocusPane::GitChanges.next(), FocusPane::Files);

        assert_eq!(FocusPane::Files.prev(), FocusPane::GitChanges);
        assert_eq!(FocusPane::GitChanges.prev(), FocusPane::Viewer);
        assert_eq!(FocusPane::Viewer.prev(), FocusPane::Files);
    }

    #[test]
    fn load_non_git_directory_sets_expected_defaults() {
        let dir = temp_dir("non_git");
        fs::write(dir.join("hello.txt"), "line 1\nline 2\n").unwrap();

        let mut state = AppState::load(dir.clone());
        assert!(state.git.is_none());
        assert_eq!(state.focus, FocusPane::Files);
        assert!(state.git_statuses_for_tree().is_empty());

        // Switching to diff mode when no diff exists sets a toast.
        state.set_view_mode(ViewMode::SplitDiff);
        assert!(state.toast.is_some());

        // Commit in non-git repo returns an Err cleanly.
        assert!(state.commit("msg").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn view_mode_and_peek_transitions() {
        let dir = temp_dir("view_modes");
        let file = dir.join("main.rs");
        fs::write(&file, "fn main() {}\n").unwrap();

        let mut state = AppState::load(dir.clone());
        state.viewer = Some(ViewerDocument {
            rel_path: "main.rs".to_string(),
            abs_path: file,
            content: FileLoadResult::Text("fn main() {}\n".to_string()),
            diff: None,
            mode: ViewMode::File,
            cursor_line: 1,
            peek_hunk_id: None,
        });

        state.cycle_view_mode();
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::File);
        assert!(
            state
                .toast
                .as_deref()
                .unwrap_or("")
                .contains("No uncommitted")
        );

        // With diff present, cycling goes Split -> Unified -> File -> Split.
        let diff = build_diff(
            "fn main() {}\n",
            "fn main() { println!(\"hi\"); }\n",
            "HEAD",
            "Working",
        );
        if let Some(doc) = state.viewer.as_mut() {
            doc.diff = Some(diff);
            doc.mode = ViewMode::SplitDiff;
        }
        state.cycle_view_mode();
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::UnifiedDiff);
        assert_eq!(state.preferred_diff_mode, ViewMode::UnifiedDiff);

        state.cycle_view_mode();
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::File);
        // preferred_diff_mode stays on last chosen diff mode.
        assert_eq!(state.preferred_diff_mode, ViewMode::UnifiedDiff);

        state.toggle_peek_hunk(Some(0));
        assert_eq!(state.viewer.as_ref().unwrap().peek_hunk_id, Some(0));
        state.toggle_peek_hunk(Some(0));
        assert_eq!(state.viewer.as_ref().unwrap().peek_hunk_id, None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn markdown_preview_toggles_from_diff_and_is_markdown_only() {
        let dir = temp_dir("markdown_preview_state");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);
        fs::write(dir.join("README.md"), "# Title\n\nold body\n").unwrap();
        fs::write(dir.join("notes.txt"), "hello\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "seed"]);
        fs::write(dir.join("README.md"), "# Title\n\nnew body\n").unwrap();

        let mut state = AppState::load(dir.clone());
        let doc = state.viewer.as_ref().expect("auto-opened README.md");
        assert_eq!(doc.rel_path, "README.md");
        assert_eq!(doc.mode, ViewMode::UnifiedDiff);

        // Preview opens rendered Markdown and returns to the mode it came from.
        state.set_view_mode(ViewMode::Preview);
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::Preview);
        state.set_view_mode(ViewMode::Preview);
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::UnifiedDiff);

        // Non-markdown files reject preview.
        let statuses = state.git_statuses_for_tree();
        assert!(state.tree.select_rel_path("notes.txt", &statuses));
        state.open_selected_tree_item(false);
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::File);
        state.set_view_mode(ViewMode::Preview);
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::File);
        assert!(state.toast.as_deref().unwrap_or("").contains("Markdown"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn change_rows_merge_scope_filter_and_group_staging() {
        let dir = temp_dir("change_rows");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);
        for file in ["a.txt", "b.txt", "d.txt"] {
            fs::write(dir.join(file), format!("{file}\n")).unwrap();
        }
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "seed"]);

        fs::write(dir.join("a.txt"), "a.txt\nchanged\n").unwrap();
        fs::remove_file(dir.join("d.txt")).unwrap();
        fs::write(dir.join("u.txt"), "new\n").unwrap();

        let mut state = AppState::load(dir.clone());
        let rows = state.change_rows();
        let summary: Vec<(&str, bool, bool)> = rows
            .iter()
            .map(|row| (row.path.as_str(), row.tracked, row.staged))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("a.txt", true, false),
                ("d.txt", true, false),
                ("u.txt", false, false)
            ]
        );
        assert_eq!(state.change_group_counts(), (0, 2, 1));

        state.set_change_filter(ChangeFilter::Deleted);
        let deleted: Vec<String> = state
            .change_rows()
            .into_iter()
            .map(|row| row.path)
            .collect();
        assert_eq!(deleted, vec!["d.txt".to_string()]);

        state.set_change_filter(ChangeFilter::All);
        state.set_change_scope(ChangeScope::Staged);
        assert!(state.change_rows().is_empty());
        state.set_change_scope(ChangeScope::Unstaged);
        assert_eq!(state.change_rows().len(), 3);
        state.set_change_scope(ChangeScope::Uncommitted);

        state.set_group_staged(true, true);
        assert!(
            state
                .change_rows()
                .iter()
                .filter(|row| row.tracked)
                .all(|row| row.staged && !row.partially_staged)
        );
        assert!(
            state
                .change_rows()
                .iter()
                .filter(|row| !row.tracked)
                .all(|row| !row.staged)
        );

        state.set_group_staged(true, false);
        assert!(
            state
                .change_rows()
                .iter()
                .filter(|row| row.tracked)
                .all(|row| !row.staged)
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commit_modes_tracked_all_and_undo() {
        let dir = temp_dir("commit_modes");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);
        fs::write(dir.join("tracked.txt"), "one\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "seed"]);

        fs::write(dir.join("tracked.txt"), "one\ntwo\n").unwrap();
        fs::write(dir.join("new.txt"), "untracked\n").unwrap();

        let mut state = AppState::load(dir.clone());
        assert_eq!(state.commit_mode, CommitMode::Tracked);
        state.commit("tracked only").expect("commit tracked");
        assert_eq!(
            state
                .git
                .as_ref()
                .unwrap()
                .last_commit
                .as_ref()
                .map(|commit| commit.subject.as_str()),
            Some("tracked only")
        );
        assert!(
            state
                .git
                .as_ref()
                .unwrap()
                .changes
                .iter()
                .any(|change| change.path == "new.txt")
        );

        state.set_commit_mode(CommitMode::All);
        assert_eq!(state.commit_mode, CommitMode::All);
        state.commit("all files").expect("commit all");
        assert!(state.git.as_ref().unwrap().changes.is_empty());

        state.undo_last_commit();
        assert_eq!(
            state
                .git
                .as_ref()
                .unwrap()
                .last_commit
                .as_ref()
                .map(|commit| commit.subject.as_str()),
            Some("tracked only")
        );
        assert!(!state.git.as_ref().unwrap().changes.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_all_diff_shows_everything_in_the_current_scope() {
        let dir = temp_dir("view_diff");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);
        fs::write(dir.join("a.txt"), "one\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "seed"]);
        fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        fs::write(dir.join("u.txt"), "untracked\n").unwrap();

        let mut state = AppState::load(dir.clone());
        state.open_all_diff();
        let doc = state.viewer.as_ref().expect("all-diff document");
        assert_eq!(doc.rel_path, "Uncommitted Changes");
        let FileLoadResult::Text(text) = &doc.content else {
            panic!("expected text diff");
        };
        assert!(text.contains("diff --git a/a.txt b/a.txt"), "{text}");
        assert!(text.contains("+two"), "{text}");
        assert!(text.contains("u.txt"), "{text}");
        assert!(state.viewer_pinned);

        let _ = fs::remove_dir_all(&dir);
    }

    fn run_git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git command");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn real_git_repo_load_stage_commit_and_refresh_flow() {
        let dir = temp_dir("real_git");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);

        fs::write(dir.join("clean.txt"), "unchanged\n").unwrap();
        fs::write(dir.join("mod.txt"), "line 1\nline 2\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "initial commit"]);

        fs::write(dir.join("mod.txt"), "line 1\nline 2 edited\n").unwrap();
        fs::write(dir.join("new.txt"), "brand new\n").unwrap();

        let mut state = AppState::load(dir.clone());
        assert!(state.git.is_some());
        let doc = state.viewer.as_ref().expect("auto-opened changed file");
        assert_eq!(doc.rel_path, "mod.txt");
        assert_eq!(doc.mode, ViewMode::UnifiedDiff);
        assert!(doc.diff.is_some());

        // Opening a clean file from tree switches to File mode.
        let statuses = state.git_statuses_for_tree();
        assert!(state.tree.select_rel_path("clean.txt", &statuses));
        state.open_selected_tree_item(false);
        let clean_doc = state.viewer.as_ref().unwrap();
        assert_eq!(clean_doc.rel_path, "clean.txt");
        assert_eq!(clean_doc.mode, ViewMode::File);
        assert!(clean_doc.diff.is_none());

        // Stage selected, stage all, unstage all, and commit.
        state.open_git_change(0);
        state.toggle_stage_selected();
        assert!(state.git.as_ref().unwrap().staged_count() >= 1);

        state.unstage_all();
        assert_eq!(state.git.as_ref().unwrap().staged_count(), 0);

        state.stage_all();
        assert_eq!(state.git.as_ref().unwrap().staged_count(), 2);

        let summary = state.commit("feat: update mod and add new").unwrap();
        assert!(summary.contains("committed "));
        assert!(state.git.as_ref().unwrap().changes.is_empty());

        // Previously modified file is now clean and switches to File mode on refresh.
        assert_eq!(state.viewer.as_ref().unwrap().mode, ViewMode::File);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mm_file_and_staging_other_file_preserve_git_cursor() {
        let dir = temp_dir("mm_cursor");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);

        fs::write(dir.join("a.txt"), "one\n").unwrap();
        fs::write(dir.join("b.txt"), "two\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "init"]);

        // Create MM on a.txt (both Staged and Unstaged) and Unstaged on b.txt.
        fs::write(dir.join("a.txt"), "one\nstaged\n").unwrap();
        run_git(&dir, &["add", "a.txt"]);
        fs::write(dir.join("a.txt"), "one\nstaged\nunstaged\n").unwrap();
        fs::write(dir.join("b.txt"), "two\nmod\n").unwrap();

        let mut state = AppState::load(dir.clone());
        let rows = state.change_rows();
        assert_eq!(rows.len(), 2, "MM entries merge into one row per path");
        let a_idx = rows
            .iter()
            .position(|row| row.path == "a.txt")
            .expect("a.txt row");
        let b_idx = rows
            .iter()
            .position(|row| row.path == "b.txt")
            .expect("b.txt row");
        assert!(rows[a_idx].staged && rows[a_idx].partially_staged);
        assert_eq!(rows[b_idx].path, "b.txt");

        // Selecting the merged MM row keeps the cursor on it.
        state.open_git_change(a_idx);
        assert_eq!(state.git_cursor, a_idx);

        // Space stages the remaining unstaged part of the MM file.
        state.toggle_stage_selected();
        let git_after = state.git.as_ref().unwrap();
        assert!(
            git_after
                .changes
                .iter()
                .filter(|c| c.path == "a.txt")
                .all(|c| c.staged)
        );
        let rows_after = state.change_rows();
        assert!(!rows_after[a_idx].partially_staged);

        // Move the cursor to b.txt and stage it: the cursor must stay on b.txt.
        let b_idx_after = rows_after
            .iter()
            .position(|row| row.path == "b.txt")
            .expect("b.txt row");
        state.open_git_change(b_idx_after);
        state.toggle_stage_selected();
        let rows_final = state.change_rows();
        let cur = &rows_final[state.git_cursor];
        assert_eq!(cur.path, "b.txt");
        assert!(cur.staged && !cur.partially_staged);

        let _ = fs::remove_dir_all(&dir);
    }

    /// Build a repo with two commits and one uncommitted working-tree change.
    fn seeded_history_repo(name: &str) -> PathBuf {
        let dir = temp_dir(name);
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);

        fs::write(dir.join("mod.txt"), "line 1\nline 2\nline 3\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "initial commit"]);

        fs::write(
            dir.join("mod.txt"),
            "line 1\nline two changed\nline 3\nnew line\n",
        )
        .unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "second commit"]);

        // Leave one uncommitted change so Pane [3] has working-tree entries too.
        fs::write(
            dir.join("mod.txt"),
            "line 1\nline two changed\nline 3\nnew line\nworking\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn history_tab_loads_commits_newest_first_and_toggles_back() {
        let dir = seeded_history_repo("history_load");
        let mut state = AppState::load(dir.clone());
        assert_eq!(state.right_tab, RightTab::Changes);
        // Loaded eagerly so the tab count is visible before opening History.
        assert!(state.history.loaded);
        assert_eq!(state.history.commits.len(), 2);

        state.set_right_tab(RightTab::History);
        assert_eq!(state.right_tab, RightTab::History);
        assert!(state.history.loaded);
        assert_eq!(state.history.commits.len(), 2);
        assert_eq!(state.history.commits[0].subject, "second commit");
        assert_eq!(state.history.commits[1].subject, "initial commit");
        assert_eq!(state.history.view, HistoryView::Commits);

        state.toggle_right_tab();
        assert_eq!(state.right_tab, RightTab::Changes);
        // Switching back to Changes does not clear loaded commits.
        assert_eq!(state.history.commits.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_history_commit_shows_commit_diff_and_pins_viewer() {
        let dir = seeded_history_repo("history_commit");
        let mut state = AppState::load(dir.clone());
        state.set_right_tab(RightTab::History);

        assert!(state.open_history_commit(0));
        assert_eq!(state.history.view, HistoryView::Detail);
        assert_eq!(state.history.cursor, 0);
        assert_eq!(state.history.detail_cursor, 0);

        let detail = state.history.detail.as_ref().expect("commit detail");
        assert_eq!(detail.files.len(), 1);
        let parent = detail.parent.clone().expect("second commit has a parent");
        let parent_short: String = parent.chars().take(7).collect();
        let commit_short = detail.summary.short_hash.clone();

        let doc = state.viewer.as_ref().expect("viewer shows commit diff");
        let diff = doc.diff.as_ref().expect("commit diff");
        assert!(diff.left_label.contains(&parent_short));
        assert!(diff.right_label.contains(&commit_short));
        assert!(diff.additions > 0);
        assert!(diff.deletions > 0);
        assert_ne!(doc.mode, ViewMode::File);
        assert!(state.viewer_pinned);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_back_returns_to_commit_list_and_drops_detail() {
        let dir = seeded_history_repo("history_back");
        let mut state = AppState::load(dir.clone());
        state.set_right_tab(RightTab::History);
        assert!(state.open_history_commit(0));
        assert!(state.history.detail.is_some());

        state.history_back();
        assert_eq!(state.history.view, HistoryView::Commits);
        assert!(state.history.detail.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_normal_change_after_history_unpins_viewer() {
        let dir = seeded_history_repo("history_unpin");
        let mut state = AppState::load(dir.clone());
        state.set_right_tab(RightTab::History);
        assert!(state.open_history_commit(0));
        assert!(state.viewer_pinned);

        state.set_right_tab(RightTab::Changes);
        state.open_git_change(0);
        assert!(!state.viewer_pinned);

        // Tree opens unpin too.
        assert!(state.open_history_commit(0));
        assert!(state.viewer_pinned);
        let statuses = state.git_statuses_for_tree();
        assert!(state.tree.select_rel_path("mod.txt", &statuses));
        state.open_selected_tree_item(false);
        assert!(!state.viewer_pinned);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_refresh_reloads_loaded_history_after_external_commit() {
        let dir = temp_dir("history_auto_refresh");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);

        fs::write(dir.join("mod.txt"), "one\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "initial commit"]);

        let mut state = AppState::load(dir.clone());
        state.set_right_tab(RightTab::History);
        assert_eq!(state.history.commits.len(), 1);
        let initial_hash = state.history.commits[0].hash.clone();

        // Commit outside the app (simulating another terminal / editor).
        fs::write(dir.join("mod.txt"), "one\ntwo\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "external commit"]);

        assert!(
            state.auto_refresh(),
            "auto_refresh should report the new HEAD / history"
        );
        assert_eq!(state.history.commits.len(), 2);
        assert_eq!(state.history.commits[0].subject, "external commit");
        assert_eq!(state.history.commits[1].hash, initial_hash);
        assert_eq!(
            state.history.cursor, 1,
            "reload_history should keep the previously selected commit by hash"
        );

        // A quiet poll with no changes must not claim a redraw.
        assert!(!state.auto_refresh());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_commit_keeps_inactive_history_and_tab_count_current() {
        let dir = temp_dir("history_revisit");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test User"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);

        fs::write(dir.join("mod.txt"), "one\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "initial commit"]);

        let mut state = AppState::load(dir.clone());
        // The count is available immediately, before the History tab is opened.
        assert!(state.history.loaded);
        assert_eq!(state.history.commits.len(), 1);
        state.set_right_tab(RightTab::History);

        // Leave History; an external commit lands and auto-refresh runs.
        state.set_right_tab(RightTab::Changes);
        fs::write(dir.join("mod.txt"), "one\ntwo\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "external while away"]);
        state.auto_refresh();

        // History stays current even while the Changes tab is active.
        assert_eq!(state.history.commits.len(), 2);
        assert_eq!(state.history.commits[0].subject, "external while away");
        state.set_right_tab(RightTab::History);
        assert_eq!(state.history.commits.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_tab_on_non_git_directory_is_empty_and_safe() {
        let dir = temp_dir("history_non_git");
        fs::write(dir.join("a.txt"), "hello\n").unwrap();

        let mut state = AppState::load(dir.clone());
        assert!(state.git.is_none());
        state.set_right_tab(RightTab::History);
        assert_eq!(state.right_tab, RightTab::History);
        assert!(state.history.loaded);
        assert!(state.history.commits.is_empty());
        assert!(!state.open_history_commit(0));
        assert!(!state.open_history_file(0));

        state.move_history_cursor(3);
        assert_eq!(state.history.cursor, 0);
        state.move_history_cursor(-3);
        assert_eq!(state.history.cursor, 0);
        state.history_back();
        assert_eq!(state.history.view, HistoryView::Commits);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_with_file_opens_parent_dir_and_selects_target_file() {
        let dir = temp_dir("load_with_file");
        run_git(&dir, &["init", "-b", "main"]);
        run_git(&dir, &["config", "user.name", "Test"]);
        run_git(&dir, &["config", "user.email", "test@glade.local"]);

        fs::write(dir.join("a_changed.txt"), "v1\n").unwrap();
        fs::write(dir.join("target.json"), "{\"ok\": true}\n").unwrap();
        fs::write(dir.join("z_last.txt"), "z\n").unwrap();
        run_git(&dir, &["add", "-A"]);
        run_git(&dir, &["commit", "-m", "init"]);

        // Modify a_changed.txt so default load() would auto-open it instead of target.json.
        fs::write(dir.join("a_changed.txt"), "v2\n").unwrap();

        let state = AppState::load_with_file(dir.clone(), dir.join("target.json"));
        assert_eq!(state.focus, FocusPane::Viewer);
        let statuses = state.git_statuses_for_tree();
        assert_eq!(
            state.tree.selected_row(&statuses).map(|r| r.rel_path),
            Some("target.json".to_string())
        );
        let viewer = state.viewer.as_ref().expect("target.json opened");
        assert_eq!(viewer.rel_path, "target.json");
        assert_eq!(viewer.mode, ViewMode::File);

        // Opening a modified file directly selects it and opens in diff mode.
        let mod_state = AppState::load_with_file(dir.clone(), dir.join("a_changed.txt"));
        assert_eq!(mod_state.focus, FocusPane::Viewer);
        let mod_viewer = mod_state.viewer.as_ref().expect("a_changed.txt opened");
        assert_eq!(mod_viewer.rel_path, "a_changed.txt");
        assert_eq!(mod_viewer.mode, mod_state.preferred_diff_mode);
        assert!(mod_viewer.diff.is_some());

        let _ = fs::remove_dir_all(&dir);
    }
}
