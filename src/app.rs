//! Central application state for `repoview`.

use crate::diff_model::{DiffData, FileLoadResult, build_diff, is_binary, load_file_preview};
use crate::fs_tree::FileTree;
use crate::git::GitRepo;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
}

impl AppState {
    /// Load initial file tree, optional Git state, and auto-open the first changed file or root file.
    pub fn load(root: PathBuf) -> Self {
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        let tree = FileTree::open(&root);
        let git = GitRepo::detect(&root);
        let mut state = Self {
            root,
            focus: FocusPane::Files,
            tree,
            git,
            git_cursor: 0,
            viewer: None,
            preferred_diff_mode: ViewMode::SplitDiff,
            commit_focused: false,
            toast: None,
        };
        state.open_initial_document();
        state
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
            .filter_map(|(k, &v)| k.strip_prefix(&prefix_slash).map(|rest| (rest.to_string(), v)))
            .collect()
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
        let Some(git) = &self.git else {
            return;
        };
        let Some(entry) = git.changes.get(idx) else {
            return;
        };
        self.git_cursor = idx;
        let repo_rel = entry.path.clone();
        let abs_path = git.workdir.join(&repo_rel);
        let statuses = self.git_statuses_for_tree();
        if let Some(tree_rel) = abs_to_rel(&self.root, &abs_path) {
            self.tree.select_rel_path(&tree_rel, &statuses);
        }
        self.open_document(repo_rel.clone(), abs_path, Some(repo_rel), true, None);
    }

    /// Move `git_cursor` by `delta` (clamped safely to `git.changes`).
    pub fn move_git_cursor(&mut self, delta: isize) {
        let Some(git) = &self.git else {
            return;
        };
        if git.changes.is_empty() {
            self.git_cursor = 0;
            return;
        }
        let max = git.changes.len() - 1;
        let next = if delta >= 0 {
            self.git_cursor.saturating_add(delta as usize).min(max)
        } else {
            self.git_cursor.saturating_sub(delta.unsigned_abs())
        };
        self.git_cursor = next;
    }

    /// Explicitly switch viewer mode. Shows a toast if diff modes are requested on a clean file.
    pub fn set_view_mode(&mut self, mode: ViewMode) {
        let Some(doc) = &mut self.viewer else {
            self.toast = Some("No file selected".to_string());
            return;
        };
        if matches!(mode, ViewMode::SplitDiff | ViewMode::UnifiedDiff) && doc.diff.is_none() {
            self.toast = Some("No uncommitted changes for this file".to_string());
            return;
        }
        doc.mode = mode;
        doc.peek_hunk_id = None;
        if matches!(mode, ViewMode::SplitDiff | ViewMode::UnifiedDiff) {
            self.preferred_diff_mode = mode;
        }
    }

    /// Cycle viewer mode: `SplitDiff -> UnifiedDiff -> File -> SplitDiff`.
    pub fn cycle_view_mode(&mut self) {
        let Some(doc) = &self.viewer else {
            self.toast = Some("No file selected".to_string());
            return;
        };
        if doc.diff.is_none() {
            self.toast = Some("No uncommitted changes for this file".to_string());
            return;
        }
        let next = match doc.mode {
            ViewMode::SplitDiff => ViewMode::UnifiedDiff,
            ViewMode::UnifiedDiff => ViewMode::File,
            ViewMode::File => ViewMode::SplitDiff,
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
        let Some(entry) = self.git.as_ref().and_then(|g| g.changes.get(self.git_cursor)).cloned() else {
            return;
        };
        self.set_staged_path(&entry.path, !entry.staged);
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
            if stage { git.stage(path) } else { git.unstage(path) }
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
            git.commit(message, true)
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
        self.tree.refresh();
        self.refresh_git_and_viewer();
        self.toast = Some("refreshed".to_string());
    }

    /// Quietly refresh file tree, Git status, and active viewer document for background polling.
    /// Returns `true` if any visible data changed and the UI should re-render.
    pub fn auto_refresh(&mut self) -> bool {
        let prev_statuses = self.git_statuses_for_tree();
        let prev_rows = self.tree.visible_rows(&prev_statuses);
        let prev_tree_cursor = self.tree.cursor;
        let prev_git_cursor = self.git_cursor;
        let prev_git = self.git.as_ref().map(|g| {
            (
                g.workdir.clone(),
                g.branch.clone(),
                g.last_commit.clone(),
                g.changes.clone(),
            )
        });
        let prev_viewer = self.viewer.clone();

        self.tree.refresh();
        self.refresh_git_and_viewer();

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
    }

    fn refresh_git_and_viewer(&mut self) {
        if self.git.is_none() {
            self.git = GitRepo::detect(&self.root);
        }
        if let Some(git) = &mut self.git {
            let prev_path = git.changes.get(self.git_cursor).map(|c| c.path.clone());
            git.refresh();
            if git.changes.is_empty() {
                self.git_cursor = 0;
            } else if let Some(prev) = prev_path
                && let Some(idx) = git.changes.iter().position(|c| c.path == prev)
            {
                self.git_cursor = idx;
            } else {
                self.git_cursor = self.git_cursor.min(git.changes.len() - 1);
            }
        }
        self.reload_viewer();
    }

    fn reload_viewer(&mut self) {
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

    fn open_document(
        &mut self,
        rel_path: String,
        abs_path: PathBuf,
        repo_rel: Option<String>,
        force_diff: bool,
        preserve: Option<(ViewMode, usize, Option<usize>)>,
    ) {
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
            ViewMode::File => ViewMode::SplitDiff,
        };

        let (mode, cursor_line, peek_hunk_id) = match preserve {
            Some((prev_mode, prev_line, prev_peek)) => {
                let next_mode = if diff.is_some() {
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
        let dir = std::env::temp_dir().join(format!("repoview_app_test_{name}_{nanos}"));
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
        assert!(state.toast.as_deref().unwrap_or("").contains("No uncommitted"));

        // With diff present, cycling goes Split -> Unified -> File -> Split.
        let diff = build_diff("fn main() {}\n", "fn main() { println!(\"hi\"); }\n", "HEAD", "Working");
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
        assert_eq!(doc.mode, ViewMode::SplitDiff);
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
        let git = state.git.as_ref().unwrap();
        let staged_idx = git
            .changes
            .iter()
            .position(|c| c.path == "a.txt" && c.staged)
            .expect("staged a.txt");
        let unstaged_a_idx = git
            .changes
            .iter()
            .position(|c| c.path == "a.txt" && !c.staged)
            .expect("unstaged a.txt");
        assert_ne!(staged_idx, unstaged_a_idx);

        // Selecting the UNSTAGED entry for an MM file must keep git_cursor on that entry.
        state.open_git_change(unstaged_a_idx);
        assert_eq!(state.git_cursor, unstaged_a_idx);

        // Pressing Space stages the unstaged entry instead of unstaging idx 0.
        state.toggle_stage_selected();
        let git_after = state.git.as_ref().unwrap();
        assert!(git_after.changes.iter().any(|c| c.path == "a.txt" && c.staged));
        assert!(!git_after.changes.iter().any(|c| c.path == "a.txt" && !c.staged));

        // Now keep a.txt open in viewer, move git_cursor to b.txt, and stage b.txt:
        // git_cursor must stay on b.txt rather than snapping back to a.txt.
        state.open_git_change(0); // opens a.txt
        let b_idx = state
            .git
            .as_ref()
            .unwrap()
            .changes
            .iter()
            .position(|c| c.path == "b.txt")
            .expect("b.txt");
        state.git_cursor = b_idx;
        state.toggle_stage_selected();
        let cur = &state.git.as_ref().unwrap().changes[state.git_cursor];
        assert_eq!(cur.path, "b.txt");
        assert!(cur.staged);

        let _ = fs::remove_dir_all(&dir);
    }
}
