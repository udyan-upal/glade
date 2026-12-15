pub mod file_tree;
pub mod git_changes;
pub mod viewer;

use crate::app::{AppState, FocusPane, HistoryView, RightTab, ViewMode, is_markdown_path};
use crate::theme;
use crate::ui::file_tree::{FileTreeCallbacks, FileTreePane};
use crate::ui::git_changes::{GitChangesCallbacks, GitChangesPane, GitChangesRender};
use crate::ui::viewer::{ViewerCallbacks, ViewerPane};
use opentui::prelude::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// Automatic background refresh interval for files, Git status, and active viewer content.
pub const AUTO_REFRESH_INTERVAL: Duration = Duration::from_secs(5);

struct UiController {
    app: App,
    state: RefCell<AppState>,
    file_tree: FileTreePane,
    viewer: ViewerPane,
    git_changes: GitChangesPane,
    status_path: Text,
    status_branch: Text,
    status_toast: Text,
    status_hints: Text,
}

impl UiController {
    fn render_all(&self) {
        let state = self.state.borrow();
        let statuses = state.git_statuses_for_tree();

        self.file_tree.render(
            &self.app,
            &state.tree,
            &statuses,
            state.focus == FocusPane::Files,
        );
        self.viewer
            .set_editor_state(state.editor_active, state.editor_dirty);
        self.viewer.render(
            &self.app,
            state.viewer.as_ref(),
            state.focus == FocusPane::Viewer,
        );
        let rows = state.change_rows();
        let (staged_count, tracked_count, untracked_count) = state.change_group_counts();
        let totals = state.change_totals();
        self.git_changes.render(
            &self.app,
            GitChangesRender {
                git: state.git.as_ref(),
                git_cursor: state.git_cursor,
                active: state.focus == FocusPane::GitChanges,
                commit_focused: state.commit_focused,
                right_tab: state.right_tab,
                history: &state.history,
                rows: &rows,
                staged_count,
                tracked_count,
                untracked_count,
                totals,
                change_scope: state.change_scope,
                change_filter: state.change_filter,
                commit_mode: state.commit_mode,
                open_menu: state.open_menu,
                commit_expanded: state.commit_expanded,
                staged_collapsed: state.staged_collapsed,
                tracked_collapsed: state.tracked_collapsed,
                untracked_collapsed: state.untracked_collapsed,
            },
        );

        self.status_path.set_text(shorten_path(&state.root));
        match &state.git {
            Some(git) => {
                self.status_branch
                    .set_text(git.branch.clone().fg(theme::GIT_ADD));
            }
            None => {
                self.status_branch.set_text("(no git)".fg(theme::MUTED));
            }
        }
        match &state.toast {
            Some(msg) => {
                let single_line = msg.split_whitespace().collect::<Vec<_>>().join(" ");
                self.status_toast
                    .set_text(format!("· {single_line}").fg(theme::GIT_MOD).bold());
                self.status_toast.visible(true);
            }
            None => {
                self.status_toast.set_text("");
                self.status_toast.visible(false);
            }
        }

        let width = self.app.size().0;
        self.update_status_hints(width, state.git.is_some(), state.commit_focused);
    }

    fn update_status_hints(&self, width: u16, is_git: bool, commit_focused: bool) {
        let spans: Vec<Span<'static>> = if commit_focused {
            vec![
                "Ctrl+Enter".fg(theme::FG).bold(),
                " commit  ".fg(theme::MUTED),
                "Esc".fg(theme::FG).bold(),
                " nav".fg(theme::MUTED),
            ]
        } else if width < 115 {
            let mut s = vec![
                "Tab".fg(theme::FG).bold(),
                " pane ".fg(theme::MUTED),
                "d".fg(theme::FG).bold(),
                " view ".fg(theme::MUTED),
            ];
            if is_git {
                s.push("c".fg(theme::FG).bold());
                s.push(" commit ".fg(theme::MUTED));
            }
            s.push("q".fg(theme::FG).bold());
            s.push(" quit".fg(theme::MUTED));
            s
        } else {
            let mut s = vec![
                "Tab".fg(theme::FG).bold(),
                " pane  ".fg(theme::MUTED),
                "j/k".fg(theme::FG).bold(),
                " move  ".fg(theme::MUTED),
                "d".fg(theme::FG).bold(),
                " view  ".fg(theme::MUTED),
            ];
            if is_git {
                s.push("Space".fg(theme::FG).bold());
                s.push(" stage  ".fg(theme::MUTED));
                s.push("c".fg(theme::FG).bold());
                s.push(" commit  ".fg(theme::MUTED));
                s.push("g".fg(theme::FG).bold());
                s.push(" changes/history  ".fg(theme::MUTED));
            }
            s.push("r".fg(theme::FG).bold());
            s.push(" refresh  ".fg(theme::MUTED));
            s.push("q".fg(theme::FG).bold());
            s.push(" quit".fg(theme::MUTED));
            s
        };
        self.status_hints.set_text(spans);
    }

    fn focus_pane(&self, pane: FocusPane) {
        let should_blur = {
            let mut state = self.state.borrow_mut();
            let was_commit = state.commit_focused;
            let was_editor = state.editor_focused;
            if state.focus == pane && !was_commit && !was_editor {
                return;
            }
            state.focus = pane;
            state.commit_focused = false;
            state.editor_focused = false;
            was_commit || was_editor
        };
        if should_blur {
            self.app.blur();
        }
        self.render_all();
    }

    fn start_editing(&self) {
        let can_focus = {
            let mut state = self.state.borrow_mut();
            if state.editor_active {
                state.editor_focused = true;
                state.focus = FocusPane::Viewer;
                true
            } else {
                let started = state.start_editing();
                if started {
                    state.editor_focused = true;
                    state.focus = FocusPane::Viewer;
                }
                started
            }
        };
        self.render_all();
        if can_focus {
            self.viewer.focus_editor();
        }
    }

    fn handle_key(&self, cx: &mut Cx<'_>, key: &KeyEvent) {
        let in_editor = {
            let state = self.state.borrow();
            state.editor_focused || self.viewer.is_editor_focused()
        };
        if in_editor {
            if key.matches("ctrl+c") {
                cx.quit();
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            if key.matches("esc") {
                {
                    let mut state = self.state.borrow_mut();
                    state.editor_focused = false;
                    if state.editor_active {
                        state.exit_editing();
                    }
                }
                self.app.blur();
                self.render_all();
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            if key.matches("enter") {
                self.viewer.editor_insert_newline();
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            if key.matches("tab") {
                self.viewer.editor_insert_tab();
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            if key.matches("shift+tab") {
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            // Let all other keys reach the editor Textarea.
            return;
        }

        let in_commit = {
            let state = self.state.borrow();
            state.commit_focused || self.git_changes.is_commit_input_focused()
        };

        if in_commit {
            if key.matches("ctrl+c") {
                cx.quit();
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            if key.matches("esc") {
                self.state.borrow_mut().commit_focused = false;
                self.app.blur();
                self.render_all();
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            if key.matches("tab") || key.matches("shift+tab") {
                // Keep Tab from moving focus out of the commit box unexpectedly.
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            // Let all other keys (including j, k, q, d, r, Space, Ctrl+Enter) reach Textarea.
            return;
        }

        if key.matches("q") || key.matches("ctrl+c") {
            cx.quit();
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("tab") {
            {
                let mut state = self.state.borrow_mut();
                state.focus = state.focus.next();
            }
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("shift+tab") {
            {
                let mut state = self.state.borrow_mut();
                state.focus = state.focus.prev();
            }
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("1") {
            self.focus_pane(FocusPane::Files);
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }
        if key.matches("2") {
            self.focus_pane(FocusPane::Viewer);
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }
        if key.matches("3") {
            self.focus_pane(FocusPane::GitChanges);
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("g") {
            let has_git = self.state.borrow().git.is_some();
            if has_git {
                {
                    let mut state = self.state.borrow_mut();
                    state.focus = FocusPane::GitChanges;
                    state.toggle_right_tab();
                    if state.right_tab == RightTab::History {
                        state.ensure_history_loaded();
                    }
                }
                self.render_all();
            } else {
                self.state.borrow_mut().toast = Some("Not a git repository".to_string());
                self.render_all();
            }
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("e") {
            self.start_editing();
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("d") {
            let (mode_changed, editor_exited) = {
                let mut state = self.state.borrow_mut();
                let before = state.viewer.as_ref().map(|v| v.mode);
                let was_editing = state.editor_active;
                state.cycle_view_mode();
                let after = state.viewer.as_ref().map(|v| v.mode);
                (before != after, was_editing && !state.editor_active)
            };
            if mode_changed {
                self.viewer.reset_scroll();
            }
            if editor_exited {
                self.app.blur();
            }
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("p") {
            let (is_markdown, editor_exited) = {
                let mut state = self.state.borrow_mut();
                let is_markdown = state
                    .viewer
                    .as_ref()
                    .is_some_and(|doc| is_markdown_path(&doc.rel_path));
                let was_editing = state.editor_active;
                if is_markdown {
                    state.set_view_mode(ViewMode::Preview);
                }
                (is_markdown, was_editing && !state.editor_active)
            };
            if editor_exited {
                self.app.blur();
            }
            if is_markdown {
                self.viewer.reset_scroll();
                self.render_all();
                cx.stop_propagation();
                cx.prevent_default();
            }
            return;
        }

        if key.matches("c") {
            let has_git = {
                let mut state = self.state.borrow_mut();
                if state.git.is_some() {
                    state.focus = FocusPane::GitChanges;
                    state.set_right_tab(RightTab::Changes);
                    state.commit_focused = true;
                    true
                } else {
                    state.toast = Some("Not a git repository".to_string());
                    false
                }
            };
            if has_git {
                self.git_changes.focus_commit_input();
            }
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("r") {
            self.state.borrow_mut().refresh_all();
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        if key.matches("esc") {
            let had_menu = {
                let mut state = self.state.borrow_mut();
                let open = state.open_menu.is_some();
                state.open_menu = None;
                open
            };
            if had_menu {
                self.render_all();
                cx.stop_propagation();
                cx.prevent_default();
                return;
            }
            let had_peek = {
                let mut state = self.state.borrow_mut();
                let open = state
                    .viewer
                    .as_ref()
                    .is_some_and(|doc| doc.peek_hunk_id.is_some());
                if open {
                    state.toggle_peek_hunk(None);
                }
                open
            };
            if had_peek {
                self.render_all();
            } else {
                let had_editor = {
                    let mut state = self.state.borrow_mut();
                    if state.editor_active {
                        state.exit_editing();
                        true
                    } else {
                        false
                    }
                };
                if had_editor {
                    self.render_all();
                } else {
                    let on_history_detail = {
                        let state = self.state.borrow();
                        state.focus == FocusPane::GitChanges
                            && state.right_tab == RightTab::History
                            && state.history.view == HistoryView::Detail
                    };
                    if on_history_detail {
                        self.state.borrow_mut().history_back();
                        self.render_all();
                    }
                }
            }
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }

        let focus = self.state.borrow().focus;
        match focus {
            FocusPane::Files => self.handle_files_key(cx, key),
            FocusPane::Viewer => self.handle_viewer_key(cx, key),
            FocusPane::GitChanges => self.handle_git_key(cx, key),
        }
    }

    fn handle_files_key(&self, cx: &mut Cx<'_>, key: &KeyEvent) {
        let mut handled = true;
        let mut reset_viewer_scroll = false;

        if key.matches("j") || key.matches("down") {
            let mut state = self.state.borrow_mut();
            let statuses = state.git_statuses_for_tree();
            state.tree.move_down(&statuses);
        } else if key.matches("k") || key.matches("up") {
            self.state.borrow_mut().tree.move_up();
        } else if key.matches("ctrl+d") || key.matches("pagedown") {
            let mut state = self.state.borrow_mut();
            let statuses = state.git_statuses_for_tree();
            state.tree.page_down(10, &statuses);
        } else if key.matches("ctrl+u") || key.matches("pageup") {
            self.state.borrow_mut().tree.page_up(10);
        } else if key.matches("enter") {
            let mut state = self.state.borrow_mut();
            let prev_path = state.viewer.as_ref().map(|v| v.rel_path.clone());
            state.open_selected_tree_item(false);
            reset_viewer_scroll = state.viewer.as_ref().map(|v| v.rel_path.clone()) != prev_path;
        } else if key.matches("h") || key.matches("left") {
            let mut state = self.state.borrow_mut();
            let statuses = state.git_statuses_for_tree();
            state.tree.collapse_selected(&statuses);
        } else if key.matches("l") || key.matches("right") {
            let mut state = self.state.borrow_mut();
            let statuses = state.git_statuses_for_tree();
            let is_file = state
                .tree
                .selected_row(&statuses)
                .is_some_and(|r| !r.is_dir);
            if is_file {
                let prev_path = state.viewer.as_ref().map(|v| v.rel_path.clone());
                state.open_selected_tree_item(false);
                reset_viewer_scroll =
                    state.viewer.as_ref().map(|v| v.rel_path.clone()) != prev_path;
            } else {
                state.tree.expand_selected(&statuses);
            }
        } else {
            handled = false;
        }

        if handled {
            if reset_viewer_scroll {
                self.viewer.reset_scroll();
            }
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
        }
    }

    fn handle_viewer_key(&self, cx: &mut Cx<'_>, key: &KeyEvent) {
        let mut handled = true;
        if key.matches("j") || key.matches("down") {
            self.viewer.scroll_lines(1);
        } else if key.matches("k") || key.matches("up") {
            self.viewer.scroll_lines(-1);
        } else if key.matches("ctrl+d") || key.matches("pagedown") {
            self.viewer.scroll_page(true);
        } else if key.matches("ctrl+u") || key.matches("pageup") {
            self.viewer.scroll_page(false);
        } else if key.matches("enter") {
            self.state.borrow_mut().toggle_peek_first_hunk();
            self.render_all();
        } else {
            handled = false;
        }

        if handled {
            cx.stop_propagation();
            cx.prevent_default();
        }
    }

    fn handle_git_key(&self, cx: &mut Cx<'_>, key: &KeyEvent) {
        if self.state.borrow().git.is_none() {
            return;
        }

        let tab = self.state.borrow().right_tab;
        match tab {
            RightTab::Changes => self.handle_changes_pane_key(cx, key),
            RightTab::History => self.handle_history_pane_key(cx, key),
        }
    }

    fn handle_changes_pane_key(&self, cx: &mut Cx<'_>, key: &KeyEvent) {
        let mut handled = true;
        let mut reset_viewer_scroll = false;

        if key.matches("j") || key.matches("down") {
            self.state.borrow_mut().move_git_cursor(1);
        } else if key.matches("k") || key.matches("up") {
            self.state.borrow_mut().move_git_cursor(-1);
        } else if key.matches("ctrl+d") || key.matches("pagedown") {
            self.state.borrow_mut().move_git_cursor(10);
        } else if key.matches("ctrl+u") || key.matches("pageup") {
            self.state.borrow_mut().move_git_cursor(-10);
        } else if key.matches("enter") {
            let mut state = self.state.borrow_mut();
            let idx = state.git_cursor;
            state.open_git_change(idx);
            reset_viewer_scroll = true;
        } else if key.matches("space") {
            self.state.borrow_mut().toggle_stage_selected();
        } else if key.matches("a") {
            self.state.borrow_mut().stage_all();
        } else if key.matches("u") {
            self.state.borrow_mut().unstage_all();
        } else {
            handled = false;
        }

        if handled {
            if reset_viewer_scroll {
                self.viewer.reset_scroll();
            }
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
        }
    }

    fn handle_history_pane_key(&self, cx: &mut Cx<'_>, key: &KeyEvent) {
        let mut handled = true;
        let mut reset_viewer_scroll = false;

        let view = self.state.borrow().history.view;

        if key.matches("j") || key.matches("down") {
            self.state.borrow_mut().move_history_cursor(1);
        } else if key.matches("k") || key.matches("up") {
            self.state.borrow_mut().move_history_cursor(-1);
        } else if key.matches("ctrl+d") || key.matches("pagedown") {
            self.state.borrow_mut().move_history_cursor(10);
        } else if key.matches("ctrl+u") || key.matches("pageup") {
            self.state.borrow_mut().move_history_cursor(-10);
        } else if key.matches("enter") || key.matches("space") {
            let opened = match view {
                HistoryView::Commits => {
                    let idx = self.state.borrow().history.cursor;
                    self.state.borrow_mut().open_history_commit(idx)
                }
                HistoryView::Detail => {
                    let idx = self.state.borrow().history.detail_cursor;
                    self.state.borrow_mut().open_history_file(idx)
                }
            };
            if opened {
                reset_viewer_scroll = true;
            }
        } else if key.matches("h") || key.matches("left") {
            match view {
                HistoryView::Commits => {
                    self.state.borrow_mut().set_right_tab(RightTab::Changes);
                }
                HistoryView::Detail => {
                    self.state.borrow_mut().history_back();
                }
            }
        } else {
            handled = false;
        }

        if handled {
            if reset_viewer_scroll {
                self.viewer.reset_scroll();
            }
            self.render_all();
            cx.stop_propagation();
            cx.prevent_default();
        }
    }
}

/// Mount the 3-pane Boxed Tokyo Night UI and Status Bar onto `app` and wire all events.
pub fn mount(app: &App, state: AppState) {
    let status_badge = Text::new(app, " glade ".fg(theme::ACCENT_FG).bg(theme::ACCENT).bold())
        .shrink(0.0)
        .wrap(WrapMode::None);

    let status_path = Text::new(app, "")
        .fg(theme::FG)
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true);

    let status_branch = Text::new(app, "")
        .fg(theme::GIT_ADD)
        .shrink(0.0)
        .wrap(WrapMode::None);

    let status_toast = Text::new(app, "")
        .fg(theme::GIT_MOD)
        .bold()
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true)
        .visible(false);

    let status_left = View::new(app)
        .row()
        .grow(1.0)
        .shrink(1.0)
        .gap(1)
        .align_items(Align::Center)
        .overflow(Overflow::Hidden)
        .child(&status_badge)
        .child(&status_path)
        .child(&status_branch)
        .child(&status_toast);

    let status_hints = Text::new(app, "")
        .fg(theme::MUTED)
        .shrink(0.0)
        .wrap(WrapMode::None);

    let status_bar = View::new(app)
        .row()
        .height(1)
        .shrink(0.0)
        .width(Length::percent(100.0))
        .bg(theme::STATUS_BG)
        .padding_edge(Edge::Right, 1)
        .gap(1)
        .justify(Justify::SpaceBetween)
        .align_items(Align::Center)
        .overflow(Overflow::Hidden)
        .child(&status_left)
        .child(&status_hints);

    let controller: Rc<UiController> = Rc::new_cyclic(|weak: &std::rc::Weak<UiController>| {
        let w_focus_tree = weak.clone();
        let w_select_tree = weak.clone();
        let file_tree = FileTreePane::new(
            app,
            FileTreeCallbacks {
                on_focus: Rc::new(move || {
                    if let Some(ctrl) = w_focus_tree.upgrade() {
                        ctrl.focus_pane(FocusPane::Files);
                    }
                }),
                on_select_row: Rc::new(move |idx, force_diff| {
                    if let Some(ctrl) = w_select_tree.upgrade() {
                        let doc_changed = {
                            let mut state = ctrl.state.borrow_mut();
                            let prev = state.viewer.as_ref().map(|v| (v.rel_path.clone(), v.mode));
                            state.tree.cursor = idx;
                            state.open_selected_tree_item(force_diff);
                            let next = state.viewer.as_ref().map(|v| (v.rel_path.clone(), v.mode));
                            prev != next
                        };
                        if doc_changed {
                            ctrl.viewer.reset_scroll();
                        }
                        ctrl.render_all();
                    }
                }),
            },
        );

        let w_focus_viewer = weak.clone();
        let w_mode_viewer = weak.clone();
        let w_peek_viewer = weak.clone();
        let w_edit_viewer = weak.clone();
        let w_save_editor = weak.clone();
        let w_editor_dirty = weak.clone();
        let w_editor_focus = weak.clone();
        let viewer = ViewerPane::new(
            app,
            ViewerCallbacks {
                on_focus: Rc::new(move || {
                    if let Some(ctrl) = w_focus_viewer.upgrade() {
                        ctrl.focus_pane(FocusPane::Viewer);
                    }
                }),
                on_mode_change: Rc::new(move |mode: ViewMode| {
                    if let Some(ctrl) = w_mode_viewer.upgrade() {
                        let editor_exited = {
                            let mut state = ctrl.state.borrow_mut();
                            let was_editing = state.editor_active;
                            state.set_view_mode(mode);
                            was_editing && !state.editor_active
                        };
                        if editor_exited {
                            ctrl.app.blur();
                        }
                        ctrl.viewer.reset_scroll();
                        ctrl.render_all();
                    }
                }),
                on_peek_toggle: Rc::new(move |hunk_id| {
                    if let Some(ctrl) = w_peek_viewer.upgrade() {
                        ctrl.state.borrow_mut().toggle_peek_hunk(hunk_id);
                        ctrl.render_all();
                    }
                }),
                on_edit_request: Rc::new(move || {
                    if let Some(ctrl) = w_edit_viewer.upgrade() {
                        ctrl.start_editing();
                    }
                }),
                on_save_editor: Rc::new(move |text: String| {
                    if let Some(ctrl) = w_save_editor.upgrade() {
                        let saved = ctrl.state.borrow_mut().save_editor(&text);
                        if saved {
                            ctrl.viewer.mark_editor_saved(&text);
                        }
                        ctrl.render_all();
                    }
                }),
                on_editor_dirty_change: Rc::new(move |dirty: bool| {
                    if let Some(ctrl) = w_editor_dirty.upgrade() {
                        let changed = {
                            let mut state = ctrl.state.borrow_mut();
                            let changed = state.editor_dirty != dirty;
                            state.editor_dirty = dirty;
                            changed
                        };
                        if changed {
                            ctrl.render_all();
                        }
                    }
                }),
                on_editor_focus_change: Rc::new(move |focused: bool| {
                    if let Some(ctrl) = w_editor_focus.upgrade() {
                        let changed = {
                            let mut state = ctrl.state.borrow_mut();
                            let changed = state.editor_focused != focused;
                            if focused {
                                state.focus = FocusPane::Viewer;
                            }
                            state.editor_focused = focused;
                            changed
                        };
                        if changed {
                            ctrl.render_all();
                        }
                    }
                }),
            },
        );
        viewer
            .container
            .grow(1.0)
            .min_width(0)
            .height(Length::percent(100.0));

        let w_focus_git = weak.clone();
        let w_select_git = weak.clone();
        let w_stage = weak.clone();
        let w_stage_all = weak.clone();
        let w_unstage_all = weak.clone();
        let w_commit = weak.clone();
        let w_commit_focus = weak.clone();
        let w_tab_change = weak.clone();
        let w_open_commit = weak.clone();
        let w_back_commits = weak.clone();
        let w_open_commit_file = weak.clone();
        let w_scope = weak.clone();
        let w_filter = weak.clone();
        let w_menu = weak.clone();
        let w_view_diff = weak.clone();
        let w_group_stage = weak.clone();
        let w_group_collapse = weak.clone();
        let w_staged_collapse = weak.clone();
        let w_push = weak.clone();
        let w_commit_mode = weak.clone();
        let w_expand = weak.clone();
        let w_copy_hash = weak.clone();
        let git_changes = GitChangesPane::new(
            app,
            GitChangesCallbacks {
                on_focus: Rc::new(move || {
                    if let Some(ctrl) = w_focus_git.upgrade() {
                        ctrl.focus_pane(FocusPane::GitChanges);
                    }
                }),
                on_select_change: Rc::new(move |idx| {
                    if let Some(ctrl) = w_select_git.upgrade() {
                        ctrl.state.borrow_mut().open_git_change(idx);
                        ctrl.viewer.reset_scroll();
                        ctrl.render_all();
                    }
                }),
                on_toggle_stage: Rc::new(move |path, stage| {
                    if let Some(ctrl) = w_stage.upgrade() {
                        ctrl.state.borrow_mut().set_staged_path(&path, stage);
                        ctrl.render_all();
                    }
                }),
                on_stage_all: Rc::new(move || {
                    if let Some(ctrl) = w_stage_all.upgrade() {
                        ctrl.state.borrow_mut().stage_all();
                        ctrl.render_all();
                    }
                }),
                on_unstage_all: Rc::new(move || {
                    if let Some(ctrl) = w_unstage_all.upgrade() {
                        ctrl.state.borrow_mut().unstage_all();
                        ctrl.render_all();
                    }
                }),
                on_commit: Rc::new(move |message| {
                    if let Some(ctrl) = w_commit.upgrade() {
                        let ok = ctrl.state.borrow_mut().commit(&message).is_ok();
                        if ok {
                            ctrl.git_changes.clear_commit_message();
                            ctrl.state.borrow_mut().commit_focused = false;
                            ctrl.app.blur();
                        }
                        ctrl.render_all();
                    }
                }),
                on_commit_focus_change: Rc::new(move |focused| {
                    if let Some(ctrl) = w_commit_focus.upgrade() {
                        let changed = {
                            let mut state = ctrl.state.borrow_mut();
                            let prev = (state.commit_focused, state.focus);
                            state.commit_focused = focused;
                            if focused {
                                state.focus = FocusPane::GitChanges;
                            }
                            prev != (state.commit_focused, state.focus)
                        };
                        if changed {
                            ctrl.render_all();
                        }
                    }
                }),
                on_tab_change: Rc::new(move |tab: RightTab| {
                    if let Some(ctrl) = w_tab_change.upgrade() {
                        {
                            let mut state = ctrl.state.borrow_mut();
                            state.set_right_tab(tab);
                            if tab == RightTab::History {
                                state.ensure_history_loaded();
                            }
                        }
                        ctrl.render_all();
                    }
                }),
                on_open_commit: Rc::new(move |idx: usize| {
                    if let Some(ctrl) = w_open_commit.upgrade() {
                        let opened = ctrl.state.borrow_mut().open_history_commit(idx);
                        if opened {
                            ctrl.viewer.reset_scroll();
                        }
                        ctrl.render_all();
                    }
                }),
                on_back_to_commits: Rc::new(move || {
                    if let Some(ctrl) = w_back_commits.upgrade() {
                        ctrl.state.borrow_mut().history_back();
                        ctrl.render_all();
                    }
                }),
                on_open_commit_file: Rc::new(move |idx: usize| {
                    if let Some(ctrl) = w_open_commit_file.upgrade() {
                        let opened = ctrl.state.borrow_mut().open_history_file(idx);
                        if opened {
                            ctrl.viewer.reset_scroll();
                        }
                        ctrl.render_all();
                    }
                }),
                on_scope_change: Rc::new(move |scope| {
                    if let Some(ctrl) = w_scope.upgrade() {
                        ctrl.state.borrow_mut().set_change_scope(scope);
                        ctrl.render_all();
                    }
                }),
                on_filter_change: Rc::new(move |filter| {
                    if let Some(ctrl) = w_filter.upgrade() {
                        ctrl.state.borrow_mut().set_change_filter(filter);
                        ctrl.render_all();
                    }
                }),
                on_toggle_menu: Rc::new(move |menu| {
                    if let Some(ctrl) = w_menu.upgrade() {
                        ctrl.state.borrow_mut().toggle_menu(menu);
                        ctrl.render_all();
                    }
                }),
                on_view_diff: Rc::new(move || {
                    if let Some(ctrl) = w_view_diff.upgrade() {
                        ctrl.state.borrow_mut().open_all_diff();
                        ctrl.viewer.reset_scroll();
                        ctrl.render_all();
                    }
                }),
                on_set_group_staged: Rc::new(move |tracked, stage| {
                    if let Some(ctrl) = w_group_stage.upgrade() {
                        ctrl.state.borrow_mut().set_group_staged(tracked, stage);
                        ctrl.render_all();
                    }
                }),
                on_toggle_group_collapsed: Rc::new(move |tracked| {
                    if let Some(ctrl) = w_group_collapse.upgrade() {
                        ctrl.state.borrow_mut().toggle_group_collapsed(tracked);
                        ctrl.render_all();
                    }
                }),
                on_toggle_staged_collapsed: Rc::new(move || {
                    if let Some(ctrl) = w_staged_collapse.upgrade() {
                        ctrl.state.borrow_mut().toggle_staged_collapsed();
                        ctrl.render_all();
                    }
                }),
                on_push: Rc::new(move |set_upstream| {
                    if let Some(ctrl) = w_push.upgrade() {
                        ctrl.state.borrow_mut().push(set_upstream);
                        ctrl.render_all();
                    }
                }),
                on_commit_mode_change: Rc::new(move |mode| {
                    if let Some(ctrl) = w_commit_mode.upgrade() {
                        ctrl.state.borrow_mut().set_commit_mode(mode);
                        ctrl.render_all();
                    }
                }),
                on_toggle_commit_expanded: Rc::new(move || {
                    if let Some(ctrl) = w_expand.upgrade() {
                        ctrl.state.borrow_mut().toggle_commit_expanded();
                        ctrl.render_all();
                    }
                }),
                on_copy_last_hash: Rc::new(move || {
                    // Copy the latest short commit hash to the system clipboard.
                    if let Some(ctrl) = w_copy_hash.upgrade() {
                        let hash = ctrl
                            .state
                            .borrow()
                            .git
                            .as_ref()
                            .and_then(|git| git.last_commit.as_ref())
                            .map(|commit| commit.hash.clone());
                        if let Some(hash) = hash {
                            let copied = ctrl.app.copy_to_clipboard(&hash);
                            ctrl.state.borrow_mut().toast = Some(if copied {
                                format!("copied {hash}")
                            } else {
                                "clipboard unavailable".to_string()
                            });
                        }
                        ctrl.render_all();
                    }
                }),
            },
        );

        UiController {
            app: app.clone(),
            state: RefCell::new(state),
            file_tree,
            viewer,
            git_changes,
            status_path,
            status_branch,
            status_toast,
            status_hints,
        }
    });

    let panes_row = View::new(app)
        .row()
        .grow(1.0)
        .min_height(0)
        .width(Length::percent(100.0))
        .gap(1)
        .child(&controller.file_tree.container)
        .child(&controller.viewer.container)
        .child(&controller.git_changes.container);

    app.root()
        .column()
        .bg(theme::BG)
        .width(Length::percent(100.0))
        .height(Length::percent(100.0))
        .child(&panes_row)
        .child(&status_bar);

    controller.render_all();

    let ctrl_keys = Rc::clone(&controller);
    app.on_key_capture(move |cx, key| {
        ctrl_keys.handle_key(cx, key);
    });

    let ctrl_resize = Rc::clone(&controller);
    app.on_resize(move |_cx, _width, _height| {
        // Re-render so width-dependent labels (tabs, status hints) match the new size.
        ctrl_resize.render_all();
    });

    let ctrl_auto_refresh = Rc::clone(&controller);
    app.set_interval(AUTO_REFRESH_INTERVAL, move |_cx| {
        let changed = ctrl_auto_refresh.state.borrow_mut().auto_refresh();
        if changed {
            ctrl_auto_refresh.render_all();
        }
    });
}

fn shorten_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        if raw.as_ref() == home {
            return "~".to_string();
        }
        let prefix = format!("{home}/");
        if let Some(rest) = raw.strip_prefix(&prefix) {
            return format!("~/{rest}");
        }
    }
    raw.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{ChangeGroup, ChangedFile, CommitInfo, GitRepo};
    use opentui::testing::TestApp;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("glade_ui_test_{name}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_git_repo(workdir: PathBuf) -> GitRepo {
        let mut status_by_path = HashMap::new();
        status_by_path.insert("main.rs".to_string(), 'M');
        GitRepo {
            workdir,
            branch: "main".to_string(),
            last_commit: Some(CommitInfo {
                hash: "4e8a1b2".to_string(),
                subject: "init scaffold".to_string(),
            }),
            changes: vec![ChangedFile {
                path: "main.rs".to_string(),
                status: 'M',
                group: ChangeGroup::Unstaged,
                staged: false,
                additions: 3,
                deletions: 1,
            }],
            status_by_path,
            upstream: None,
            ahead: 0,
        }
    }

    #[test]
    fn renders_three_pane_layout_and_status_bar_wide_and_narrow() {
        let dir = temp_dir("layout");
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{:?}: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.name", "Test User"]);
        run(&["config", "user.email", "test@example.com"]);
        fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-m", "init"]);

        let app = TestApp::new(158, 40);
        let state = AppState::load(dir.clone());
        mount(&app, state);

        let screen = app.text();
        assert!(screen.contains("[1] Files"), "missing [1] Files:\n{screen}");
        assert!(
            screen.contains("Changes ("),
            "missing Changes header:\n{screen}"
        );
        assert!(screen.contains("History"), "missing History tab:\n{screen}");
        assert!(
            screen.contains("History (1)"),
            "History count should be visible before opening the tab:\n{screen}"
        );
        assert!(screen.contains("glade"), "missing status badge:\n{screen}");

        // Narrow terminal sanity (100x28) should not panic, garble borders, or clip header counts.
        app.resize(100, 28);
        let narrow = app.text();
        assert!(
            narrow.contains("1 items"),
            "narrow clipped Files count:\n{narrow}"
        );
        assert!(
            narrow.contains("History"),
            "narrow missing History tab:\n{narrow}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_git_directory_shows_empty_state_and_hides_commit_box() {
        let dir = temp_dir("non_git_ui");
        fs::write(dir.join("notes.txt"), "hello\n").unwrap();

        let app = TestApp::new(120, 32);
        let state = AppState::load(dir.clone());
        assert!(state.git.is_none());
        mount(&app, state);

        let screen = app.text();
        assert!(
            screen.contains("Not a git repository"),
            "expected non-git message:\n{screen}"
        );
        assert!(
            screen.contains("(no git)"),
            "expected (no git) in status:\n{screen}"
        );
        assert!(
            !screen.contains("Commit message"),
            "commit box should be hidden in non-git dir:\n{screen}"
        );

        // Pressing 'c' in non-git dir shows toast and does NOT focus a commit box.
        app.press("c");
        let after_c = app.text();
        assert!(
            after_c.contains("Not a git repository"),
            "expected toast or empty state:\n{after_c}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_and_number_keys_switch_focus_cleanly() {
        let dir = temp_dir("focus_switch");
        fs::write(dir.join("a.txt"), "a\n").unwrap();

        let app = TestApp::new(120, 30);
        let state = AppState::load(dir.clone());
        mount(&app, state);

        // Pane [1] starts active with BORDER_ACTIVE color on top-left corner.
        let cap1 = app.render();
        assert_eq!(cap1.cell(0, 0).unwrap().fg, theme::BORDER_ACTIVE);

        app.press("tab");
        let cap2 = app.render();
        assert_eq!(cap2.cell(0, 0).unwrap().fg, theme::BORDER);

        app.press("3");
        let cap3 = app.render();
        assert_eq!(cap3.cell(119, 0).unwrap().fg, theme::BORDER_ACTIVE);

        app.press("shift+tab");
        let cap4 = app.render();
        assert_eq!(cap4.cell(119, 0).unwrap().fg, theme::BORDER);
        assert_eq!(cap4.cell(0, 0).unwrap().fg, theme::BORDER);

        app.press("1");
        let cap5 = app.render();
        assert_eq!(cap5.cell(0, 0).unwrap().fg, theme::BORDER_ACTIVE);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commit_input_isolates_navigation_keys_and_esc_exits() {
        let dir = temp_dir("commit_iso");
        fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();

        let app = TestApp::new(140, 36);
        let mut state = AppState::load(dir.clone());
        state.git = Some(fake_git_repo(dir.clone()));
        mount(&app, state);

        let initial = app.text();
        assert!(
            initial.contains("4e8a1b2"),
            "expected last commit hash:\n{initial}"
        );
        assert!(initial.contains("Tracked"));

        // Focus commit input via 'c'.
        app.press("c");
        app.render();

        // Typing j, k, q, d, r, Space must go into Textarea and NOT quit or trigger actions.
        app.type_text("fix: j k q d r");
        assert!(!app.is_quitting(), "q inside commit box must not quit!");

        let with_text = app.text();
        assert!(
            with_text.contains("fix: j k q d r"),
            "expected typed text in commit box:\n{with_text}"
        );
        assert!(
            with_text.contains("Commit Tracked"),
            "expected the commit button label:\n{with_text}"
        );

        // Esc exits commit focus back to normal navigation.
        app.press("esc");
        app.render();
        assert!(!app.is_quitting());

        // Now 'q' in normal mode quits cleanly.
        app.press("q");
        assert!(app.is_quitting(), "q after Esc should quit");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn end_to_end_git_stage_view_cycle_and_ctrl_enter_commit() {
        let dir = temp_dir("e2e_git");
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{:?}: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.name", "Test User"]);
        run(&["config", "user.email", "test@example.com"]);
        fs::write(dir.join("main.rs"), "fn main() {\n    let x = 1;\n}\n").unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-m", "initial"]);

        fs::write(dir.join("main.rs"), "fn main() {\n    let x = 2;\n}\n").unwrap();

        let app = TestApp::new(158, 40);
        let state = AppState::load(dir.clone());
        mount(&app, state);

        let initial = app.text();
        assert!(initial.contains("main.rs"));
        assert!(initial.contains("Tracked"));

        // Default diff mode is Unified; cycle with 'd': Unified -> File -> Split -> Unified.
        assert!(
            initial.contains("Unified Diff"),
            "modified files should open as Unified diff:\n{initial}"
        );

        app.press("d");
        let file_view = app.text();
        assert!(
            file_view.contains("Git gutter active"),
            "expected File view:\n{file_view}"
        );

        app.press("d");
        let split_view = app.text();
        assert!(
            split_view.contains("Original"),
            "expected Split Diff:\n{split_view}"
        );

        app.press("d");
        let unified_again = app.text();
        assert!(
            unified_again.contains("Unified Diff"),
            "expected Unified Diff again:\n{unified_again}"
        );

        // Switch to Git Changes pane, stage with Space, then commit via c + Ctrl+Enter.
        app.press("3");
        app.press("space");
        let staged_screen = app.text();
        assert!(
            staged_screen.contains("Tracked"),
            "expected Tracked group:\n{staged_screen}"
        );
        assert!(
            staged_screen.contains("Commit Tracked"),
            "expected commit button label:\n{staged_screen}"
        );

        app.press("c");
        app.type_text("feat: update x");
        app.press("ctrl+enter");

        let after_commit = app.text();
        assert!(
            after_commit.contains("Working tree clean"),
            "expected clean tree after commit:\n{after_commit}"
        );
        assert!(
            after_commit.contains("feat: update x"),
            "expected new commit in preview:\n{after_commit}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    fn find_text_coords(cap: &opentui::testing::Capture, needle: &str) -> Option<(u16, u16)> {
        let rendered = cap.text();
        for (y, line) in rendered.lines().enumerate() {
            if let Some(byte_idx) = line.find(needle) {
                let col = line[..byte_idx].chars().count() as u16;
                return Some((col, y as u16));
            }
        }
        None
    }

    #[test]
    fn cross_pane_single_click_focuses_and_opens_target_and_narrow_git_headers_fit() {
        let dir = temp_dir("cross_click");
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{:?}: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.name", "Test User"]);
        run(&["config", "user.email", "test@example.com"]);
        fs::write(dir.join("alpha.txt"), "clean alpha\n").unwrap();
        fs::write(dir.join("beta.rs"), "fn beta() { let v = 1; }\n").unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-m", "init"]);

        fs::write(dir.join("beta.rs"), "fn beta() { let v = 2; }\n").unwrap();

        let app = TestApp::new(140, 36);
        let state = AppState::load(dir.clone());
        mount(&app, state);

        // Start in Pane [1], auto-opened beta.rs. Click alpha.txt in Pane [1] to open clean File view.
        let cap = app.render();
        let (ax, ay) = find_text_coords(&cap, "alpha.txt").expect("alpha.txt in tree");
        app.click(ax, ay);
        let after_alpha = app.text();
        assert!(
            after_alpha.contains("[2] alpha.txt"),
            "expected alpha.txt open:\n{after_alpha}"
        );

        // Now Pane [1] is active; single-click beta.rs inside Pane [3] (Git Changes).
        // Must BOTH focus Pane [3] AND open beta.rs diff on the VERY FIRST click!
        let cap2 = app.render();
        // Find beta.rs in the right-hand pane (x >= 100).
        let right_row = (0..36u16)
            .find_map(|y| {
                let line = cap2.row(u32::from(y));
                let byte_idx = line.rfind("beta.rs")?;
                let col = line[..byte_idx].chars().count() as u16;
                (col >= 100).then_some((col, y))
            })
            .expect("beta.rs in Pane [3]");
        app.click(right_row.0, right_row.1);

        let after_right_click = app.render();
        assert_eq!(
            after_right_click.cell(139, 0).unwrap().fg,
            theme::BORDER_ACTIVE,
            "Pane [3] should focus on single click"
        );
        let after_right_text = after_right_click.text();
        assert!(
            after_right_text.contains("[2] beta.rs"),
            "single click in Pane [3] must open beta.rs immediately:\n{after_right_text}"
        );

        // Now Pane [3] is active; single-click alpha.txt in Pane [1] (left pane).
        // Must BOTH focus Pane [1] AND open alpha.txt on the VERY FIRST click!
        let (ax2, ay2) =
            find_text_coords(&after_right_click, "alpha.txt").expect("alpha.txt in Pane [1]");
        app.click(ax2, ay2);
        let after_left_click = app.render();
        assert_eq!(
            after_left_click.cell(0, 0).unwrap().fg,
            theme::BORDER_ACTIVE,
            "Pane [1] should focus on single click"
        );
        assert!(
            after_left_click.text().contains("[2] alpha.txt"),
            "single click in Pane [1] must open alpha.txt immediately"
        );

        // Verify narrow 100x28 rendering with active git changes doesn't clip header counts.
        app.resize(100, 28);
        let narrow = app.text();
        assert!(
            narrow.contains("2 items"),
            "narrow missing Pane [1] count:\n{narrow}"
        );
        // Counts are dropped on narrow panes so the tab names stay readable.
        assert!(
            narrow.contains("Changes"),
            "narrow clipped Pane [3] tab:\n{narrow}"
        );
        assert!(
            narrow.contains("History"),
            "narrow missing History tab:\n{narrow}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_tab_commit_detail_diff_and_back_navigation() {
        let dir = temp_dir("history_tab");
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{:?}: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.name", "Test User"]);
        run(&["config", "user.email", "test@example.com"]);
        fs::write(dir.join("main.rs"), "fn main() {\n    let x = 1;\n}\n").unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-m", "first"]);
        fs::write(dir.join("main.rs"), "fn main() {\n    let x = 2;\n}\n").unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-m", "second"]);

        let app = TestApp::new(158, 40);
        let state = AppState::load(dir.clone());
        mount(&app, state);

        // Clicking the History tab in the Pane [3] header switches tabs.
        let cap = app.render();
        let (hx, hy) = find_text_coords(&cap, "History").expect("History tab in header");
        app.click(hx, hy);
        let after_click = app.text();
        assert!(
            after_click.contains("second"),
            "clicking History should show commits:\n{after_click}"
        );
        assert!(
            !after_click.contains("Working tree clean"),
            "History tab should replace the Changes list:\n{after_click}"
        );

        // Back to Changes and into History again via the global `g` toggle.
        app.press("g");
        let changes = app.text();
        assert!(
            changes.contains("Changes ("),
            "g should toggle back to Changes:\n{changes}"
        );
        app.press("g");
        let history = app.text();
        assert!(
            history.contains("History"),
            "g should show History tab:\n{history}"
        );
        assert!(
            history.contains("second"),
            "history should list latest commit subject:\n{history}"
        );

        // Enter on the newest commit opens the Detail (changed files) view.
        app.press("enter");
        let detail = app.render();
        let file_in_pane = (0..40u16).any(|y| {
            let line = detail.row(u32::from(y));
            line.rfind("main.rs")
                .is_some_and(|byte_idx| line[..byte_idx].chars().count() >= 100)
        });
        assert!(
            file_in_pane,
            "commit detail should list main.rs in Pane [3]:\n{}",
            detail.text()
        );
        assert!(
            detail.text().contains("second"),
            "detail should keep commit subject visible:\n{}",
            detail.text()
        );

        // Enter on the changed file renders its diff in the viewer.
        app.press("enter");
        let diff = app.text();
        assert!(
            diff.contains("let x = 2;"),
            "viewer should show the newer revision line:\n{diff}"
        );
        assert!(
            diff.contains("let x = 1;") || diff.contains("first"),
            "viewer should show diff context from the parent revision:\n{diff}"
        );

        // Esc returns to the commit list (no hunk peek open).
        app.press("esc");
        let back_to_commits = app.text();
        assert!(
            back_to_commits.contains("second"),
            "esc from detail should return to commit list:\n{back_to_commits}"
        );

        // Global `g` returns to the Changes list with the commit box visible.
        app.press("g");
        let final_changes = app.text();
        assert!(
            final_changes.contains("Changes ("),
            "g should return to Changes tab:\n{final_changes}"
        );
        assert!(
            final_changes.contains("Commit message"),
            "commit box should be visible on Changes tab:\n{final_changes}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_refresh_every_five_seconds_picks_up_external_changes_without_losing_commit_draft() {
        use std::process::Command;

        let dir = temp_dir("auto-refresh");
        let run = |args: &[&str]| {
            let status = Command::new("git")
                .args(args)
                .current_dir(&dir)
                .status()
                .expect("git command");
            assert!(status.success(), "git {args:?} failed");
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.name", "Tester"]);
        run(&["config", "user.email", "tester@example.com"]);
        fs::write(dir.join("main.rs"), "fn main() { let x = 1; }\n").unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-m", "init"]);

        let app = TestApp::new(140, 36);
        let state = AppState::load(dir.clone());
        mount(&app, state);

        let before = app.text();
        assert!(before.contains("Working tree clean"));
        assert!(!before.contains("added_later.txt"));

        // Focus commit input and type a draft message to verify auto-refresh doesn't wipe it.
        app.press("c");
        app.type_text("wip draft");

        // Make external changes on disk without pressing `r`.
        fs::write(dir.join("main.rs"), "fn main() { let x = 999; }\n").unwrap();
        fs::write(dir.join("added_later.txt"), "hello auto refresh\n").unwrap();

        // Advance 4 seconds: timer must NOT have fired yet.
        app.advance(Duration::from_secs(4));
        let at_4s = app.text();
        assert!(
            !at_4s.contains("added_later.txt"),
            "should not refresh before 5s:\n{at_4s}"
        );

        // Advance 1 more second (total 5s): auto-refresh fires automatically!
        app.advance(Duration::from_secs(1));
        let at_5s = app.text();
        assert!(
            at_5s.contains("added_later.txt"),
            "expected new file after 5s auto-refresh:\n{at_5s}"
        );
        assert!(
            at_5s.contains("Changes (2)"),
            "expected git changes updated after 5s auto-refresh:\n{at_5s}"
        );
        assert!(
            at_5s.contains("let x = 999;"),
            "expected open viewer reloaded after 5s auto-refresh:\n{at_5s}"
        );
        assert!(
            at_5s.contains("wip draft"),
            "commit draft should survive 5s auto-refresh:\n{at_5s}"
        );
        assert!(
            !at_5s.contains("· refreshed"),
            "background auto-refresh should stay quiet without spamming toast"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
