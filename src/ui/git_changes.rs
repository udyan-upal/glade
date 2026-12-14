//! Pane [3]: tabbed Git Changes / History pane with a docked Commit box.

use crate::app::{HistoryState, HistoryView, RightTab};
use crate::git::{ChangeGroup, ChangedFile, CommitDetail, CommitFile, CommitSummary, GitRepo};
use crate::theme;
use opentui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Callbacks triggered by user interactions inside Pane [3].
pub struct GitChangesCallbacks {
    pub on_focus: Rc<dyn Fn()>,
    pub on_select_change: Rc<dyn Fn(usize)>,
    pub on_toggle_stage: Rc<dyn Fn(String, bool)>,
    pub on_stage_all: Rc<dyn Fn()>,
    pub on_unstage_all: Rc<dyn Fn()>,
    pub on_commit: Rc<dyn Fn(String)>,
    pub on_commit_focus_change: Rc<dyn Fn(bool)>,
    pub on_tab_change: Rc<dyn Fn(RightTab)>,
    pub on_open_commit: Rc<dyn Fn(usize)>,
    pub on_back_to_commits: Rc<dyn Fn()>,
    pub on_open_commit_file: Rc<dyn Fn(usize)>,
}

/// Everything Pane [3] needs to paint one frame.
pub struct GitChangesRender<'a> {
    pub git: Option<&'a GitRepo>,
    pub git_cursor: usize,
    pub active: bool,
    pub commit_focused: bool,
    pub right_tab: RightTab,
    pub history: &'a HistoryState,
}

/// Persistent widget handle for Pane [3] (Changes / History + Commit box).
pub struct GitChangesPane {
    pub container: View,
    tab_changes: View,
    tab_changes_label: Text,
    tab_history: View,
    tab_history_label: Text,
    non_git_state: View,
    scroll: ScrollBox,
    commit_box: View,
    commit_input: Textarea,
    commit_button: View,
    commit_btn_label: Text,
    last_commit_text: Text,
    counts: Rc<Cell<(usize, usize)>>,
    /// Hash of the commit detail currently rendered (used to reset scroll when it changes).
    rendered_detail: Cell<Option<String>>,
    callbacks: GitChangesCallbacks,
}

impl GitChangesPane {
    pub fn new(app: &App, callbacks: GitChangesCallbacks) -> Self {
        let tab_changes_label = Text::new(app, "Changes")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);

        let tab_changes = View::new(app)
            .row()
            .grow(1.0)
            .height(1)
            .min_width(0)
            .bg(theme::COMMIT_BG)
            .justify(Justify::Center)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&tab_changes_label);

        let tab_history_label = Text::new(app, "History")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);

        let tab_history = View::new(app)
            .row()
            .grow(1.0)
            .height(1)
            .min_width(0)
            .bg(theme::COMMIT_BG)
            .justify(Justify::Center)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&tab_history_label);

        let tab_divider = Text::new(app, "│")
            .fg(theme::DIM)
            .bg(theme::COMMIT_BG)
            .wrap(WrapMode::None)
            .shrink(0.0)
            .selectable(false);

        let tab_bar = View::new(app)
            .row()
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .bg(theme::COMMIT_BG)
            .overflow(Overflow::Hidden)
            .child(&tab_changes)
            .child(&tab_divider)
            .child(&tab_history);

        // Breathing room between the tab strip and the first content row.
        let tab_gap = View::new(app)
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .bg(theme::BG);

        let non_git_state = View::new(app)
            .column()
            .grow(1.0)
            .width(Length::percent(100.0))
            .justify(Justify::Center)
            .align_items(Align::Center)
            .padding_x(1)
            .visible(false)
            .child(&Text::new(app, "∅").fg(theme::DIM).align(Alignment::Center))
            .child(
                &Text::new(app, "Not a git repository")
                    .fg(theme::MUTED)
                    .align(Alignment::Center),
            )
            .child(
                &Text::new(app, "File browsing works normally")
                    .fg(theme::DIM)
                    .align(Alignment::Center),
            );

        let scroll = ScrollBox::new(app)
            .grow(1.0)
            .width(Length::percent(100.0))
            .axes(false, true)
            .focusable(false)
            .scrollbar_colors(theme::MUTED, theme::SURFACE);

        let commit_input = Textarea::new(app)
            .placeholder("Commit message... (Ctrl+Enter)")
            .placeholder_color(theme::MUTED)
            .colors(theme::FG, theme::SURFACE)
            .focused_colors(theme::SELECT_FG, theme::ACCENT_SOFT)
            .cursor_color(theme::ACCENT)
            .height(3)
            .width(Length::percent(100.0))
            .wrap(WrapMode::Word)
            .bind("ctrl+enter", EditorAction::Submit);

        let commit_btn_label = Text::new(app, "✓ Nothing to commit")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);

        let commit_button = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .bg(theme::SURFACE)
            .justify(Justify::Center)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&commit_btn_label);

        let last_commit_text = Text::new(app, "● (no commits yet)")
            .fg(theme::DIM)
            .height(1)
            .width(Length::percent(100.0))
            .wrap(WrapMode::None)
            .truncate(true);

        let commit_box = View::new(app)
            .column()
            .width(Length::percent(100.0))
            .bg(theme::COMMIT_BG)
            .border(BorderStyle::Single)
            .border_sides(Sides::TOP)
            .border_color(theme::BORDER)
            .padding_x(1)
            .row_gap(1)
            .shrink(0.0)
            .child(&commit_input)
            .child(&commit_button)
            .child(&last_commit_text);

        let container = View::new(app)
            .border(theme::BORDER_STYLE)
            .border_color(theme::BORDER)
            .bg(theme::BG)
            .column()
            .width(Length::percent(21.0))
            .height(Length::percent(100.0))
            .overflow(Overflow::Hidden)
            .child(&tab_bar)
            .child(&tab_gap)
            .child(&non_git_state)
            .child(&scroll)
            .child(&commit_box);

        let counts = Rc::new(Cell::new((0usize, 0usize)));

        let on_focus = Rc::clone(&callbacks.on_focus);
        container.on_mouse(move |_cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                on_focus();
            }
        });

        // Tab bar: clickable left/right halves.
        {
            let on_focus_tab = Rc::clone(&callbacks.on_focus);
            let on_tab = Rc::clone(&callbacks.on_tab_change);
            tab_changes.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tab();
                on_tab(RightTab::Changes);
            });
            tab_changes.on_mouse(move |cx, event| {
                if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                    cx.stop_propagation();
                }
            });
        }
        {
            let on_focus_tab = Rc::clone(&callbacks.on_focus);
            let on_tab = Rc::clone(&callbacks.on_tab_change);
            tab_history.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tab();
                on_tab(RightTab::History);
            });
            tab_history.on_mouse(move |cx, event| {
                if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                    cx.stop_propagation();
                }
            });
        }

        commit_input.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        let on_commit_focus = Rc::clone(&callbacks.on_commit_focus_change);
        commit_input.on_focus(move |_cx, focused| {
            on_commit_focus(focused);
        });

        let counts_for_change = Rc::clone(&counts);
        let btn_for_change = commit_button.clone();
        let label_for_change = commit_btn_label.clone();
        commit_input.on_change(move |_cx, text| {
            let (total, staged) = counts_for_change.get();
            update_commit_button_visual(
                &btn_for_change,
                &label_for_change,
                total,
                staged,
                !text.trim().is_empty(),
            );
        });

        let on_commit_submit = Rc::clone(&callbacks.on_commit);
        commit_input.on_submit(move |_cx, text| {
            on_commit_submit(text.to_string());
        });

        let on_commit_click = Rc::clone(&callbacks.on_commit);
        let on_focus_btn = Rc::clone(&callbacks.on_focus);
        let input_for_click = commit_input.clone();
        let counts_for_click = Rc::clone(&counts);
        commit_button.on_click(move |_cx, _event| {
            on_focus_btn();
            let (total, _) = counts_for_click.get();
            let msg = input_for_click.text();
            if total > 0 && !msg.trim().is_empty() {
                on_commit_click(msg);
            } else if total > 0 {
                input_for_click.focus();
            }
        });
        commit_button.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        Self {
            container,
            tab_changes,
            tab_changes_label,
            tab_history,
            tab_history_label,
            non_git_state,
            scroll,
            commit_box,
            commit_input,
            commit_button,
            commit_btn_label,
            last_commit_text,
            counts,
            rendered_detail: Cell::new(None),
            callbacks,
        }
    }

    pub fn focus_commit_input(&self) {
        self.commit_input.focus();
    }

    pub fn is_commit_input_focused(&self) -> bool {
        self.commit_input.is_focused()
    }

    pub fn commit_message(&self) -> String {
        self.commit_input.text()
    }

    pub fn clear_commit_message(&self) {
        self.commit_input.set_text("");
    }

    pub fn render(&self, app: &App, view: GitChangesRender<'_>) {
        let GitChangesRender {
            git,
            git_cursor,
            active,
            commit_focused,
            right_tab,
            history,
        } = view;
        let border_color = if active || commit_focused {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        };
        self.container.border_color(border_color);

        let history_active = matches!(right_tab, RightTab::History);
        self.render_tabs(app, git, history, history_active);

        let Some(git) = git else {
            self.non_git_state.visible(true);
            self.scroll.visible(false);
            self.commit_box.visible(false);
            self.counts.set((0, 0));
            return;
        };

        self.non_git_state.visible(false);
        self.scroll.visible(true);

        if history_active {
            self.commit_box.visible(false);
            self.render_history(app, history, active);
        } else {
            self.commit_box.visible(true);
            self.render_changes(app, git, git_cursor, active, commit_focused);
        }
    }

    fn render_tabs(
        &self,
        app: &App,
        git: Option<&GitRepo>,
        history: &HistoryState,
        history_active: bool,
    ) {
        let changes_full = match git {
            Some(git) => format!("Changes ({})", git.changes.len()),
            None => "Changes".to_string(),
        };
        let history_full = if history.loaded && git.is_some() {
            format!("History ({})", history.commits.len())
        } else {
            "History".to_string()
        };

        // The tab bar splits Pane [3] (21%) in half. Drop the counts rather than let
        // narrow terminals elide the tab names ("Cha... (0) His...(2)").
        let tab_budget = (((app.size().0 as f64 * 0.21) - 4.0) / 2.0)
            .floor()
            .max(0.0) as usize;
        let show_counts = changes_full.chars().count() <= tab_budget
            && history_full.chars().count() <= tab_budget;
        let changes_label = if show_counts {
            changes_full
        } else {
            "Changes".to_string()
        };
        let history_label = if show_counts {
            history_full
        } else {
            "History".to_string()
        };

        let changes_bg = if history_active {
            theme::COMMIT_BG
        } else {
            theme::SURFACE
        };
        let history_bg = if history_active {
            theme::SURFACE
        } else {
            theme::COMMIT_BG
        };
        self.tab_changes.bg(changes_bg);
        self.tab_history.bg(history_bg);

        set_tab_label(&self.tab_changes_label, changes_label, !history_active);
        set_tab_label(&self.tab_history_label, history_label, history_active);
    }

    fn render_changes(
        &self,
        app: &App,
        git: &GitRepo,
        git_cursor: usize,
        active: bool,
        commit_focused: bool,
    ) {
        let total = git.changes.len();
        let staged = git.staged_count();
        self.counts.set((total, staged));

        self.commit_box.border_color(if commit_focused {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        });

        let has_msg = !self.commit_input.text().trim().is_empty();
        update_commit_button_visual(
            &self.commit_button,
            &self.commit_btn_label,
            total,
            staged,
            has_msg,
        );

        match &git.last_commit {
            Some(commit) => {
                self.last_commit_text.set_text(vec![
                    "● ".fg(theme::ACCENT),
                    commit.hash.clone().fg(theme::ACCENT).bold(),
                    " ".into(),
                    commit.subject.clone().fg(theme::MUTED),
                ]);
            }
            None => {
                self.last_commit_text
                    .set_text("● (no commits yet)".fg(theme::DIM));
            }
        }

        self.rendered_detail.set(None);
        self.scroll.clear();
        if git.changes.is_empty() {
            let empty = View::new(app)
                .column()
                .width(Length::percent(100.0))
                .padding_y(2)
                .align_items(Align::Center)
                .child(&Text::new(app, "✓").fg(theme::GIT_ADD).bold())
                .child(&Text::new(app, "Working tree clean").fg(theme::FG))
                .child(&Text::new(app, "All changes committed").fg(theme::DIM));
            self.scroll.add(&empty);
            return;
        }

        let mut last_group: Option<ChangeGroup> = None;
        let mut cursor_visual_row = 0usize;
        let mut visual_row = 0usize;

        for (idx, item) in git.changes.iter().enumerate() {
            if last_group != Some(item.group) {
                let header = self.build_group_header(app, item.group);
                self.scroll.add(&header);
                last_group = Some(item.group);
                visual_row += 1;
            }
            let selected = idx == git_cursor;
            if selected {
                cursor_visual_row = visual_row;
            }
            let row = self.build_change_row(app, idx, item, selected, active);
            self.scroll.add(&row);
            visual_row += 1;
        }

        self.ensure_cursor_visible(cursor_visual_row);
    }

    fn render_history(&self, app: &App, history: &HistoryState, active: bool) {
        self.scroll.clear();
        if matches!(history.view, HistoryView::Detail)
            && let Some(detail) = history.detail.as_ref()
        {
            self.render_commit_detail(app, history, detail, active);
            return;
        }
        self.render_commits(app, history, active);
    }

    fn render_commits(&self, app: &App, history: &HistoryState, active: bool) {
        self.rendered_detail.set(None);

        if history.commits.is_empty() {
            let empty = View::new(app)
                .column()
                .width(Length::percent(100.0))
                .padding_y(2)
                .align_items(Align::Center)
                .child(&Text::new(app, "No commits yet").fg(theme::FG))
                .child(&Text::new(app, "History is empty").fg(theme::DIM));
            self.scroll.add(&empty);
            return;
        }

        let selected_idx = history.cursor.min(history.commits.len() - 1);
        for (idx, commit) in history.commits.iter().enumerate() {
            let row = self.build_commit_row(app, idx, commit, idx == selected_idx, active);
            self.scroll.add(&row);
        }

        self.ensure_cursor_visible(selected_idx);
    }

    fn render_commit_detail(
        &self,
        app: &App,
        history: &HistoryState,
        detail: &CommitDetail,
        active: bool,
    ) {
        let key = detail.summary.hash.clone();
        let previous = self.rendered_detail.replace(Some(key));
        if previous.as_deref() != Some(detail.summary.hash.as_str()) {
            self.scroll.scroll_to(0.0, 0.0);
        }

        // Row 0: back to the commit list.
        let back_text = Text::new(app, "← All commits".fg(theme::MUTED))
            .bg(theme::BG)
            .grow(1.0)
            .shrink(1.0)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);
        let back_row = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .bg(theme::BG)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&back_text);
        {
            let on_focus = Rc::clone(&self.callbacks.on_focus);
            let on_back = Rc::clone(&self.callbacks.on_back_to_commits);
            back_row.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus();
                on_back();
            });
            back_row.on_mouse(move |cx, event| {
                if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                    cx.stop_propagation();
                }
            });
        }
        self.scroll.add(&back_row);

        // Row 1: commit summary (short hash + subject).
        let summary_text = Text::new(
            app,
            vec![
                detail.summary.short_hash.clone().fg(theme::ACCENT).bold(),
                "  ".into(),
                detail.summary.subject.clone().fg(theme::FG).bold(),
            ],
        )
        .bg(theme::BG)
        .grow(1.0)
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true)
        .selectable(false);
        self.scroll.add(&header_row(app, &summary_text));

        // Row 2: author · date.
        let meta_text = Text::new(
            app,
            format!("{} · {}", detail.summary.author, detail.summary.date).fg(theme::DIM),
        )
        .bg(theme::BG)
        .grow(1.0)
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true)
        .selectable(false);
        self.scroll.add(&header_row(app, &meta_text));

        // Row 3: files-changed count header.
        let files_count = detail.files.len();
        let files_label = if files_count == 1 {
            "1 file changed".to_string()
        } else {
            format!("{files_count} files changed")
        };
        let files_header = Text::new(app, files_label.fg(theme::MUTED).bold())
            .bg(theme::BG)
            .grow(1.0)
            .shrink(1.0)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);
        self.scroll.add(&header_row(app, &files_header));

        if detail.files.is_empty() {
            let empty = View::new(app)
                .column()
                .width(Length::percent(100.0))
                .padding_y(2)
                .align_items(Align::Center)
                .child(&Text::new(app, "No file changes").fg(theme::DIM));
            self.scroll.add(&empty);
            return;
        }

        let selected_idx = history.detail_cursor.min(detail.files.len() - 1);
        for (idx, file) in detail.files.iter().enumerate() {
            let row = self.build_commit_file_row(app, idx, file, idx == selected_idx, active);
            self.scroll.add(&row);
        }

        // Four header rows (back, summary, meta, files header) precede the file rows.
        self.ensure_cursor_visible(4 + selected_idx);
    }

    fn build_group_header(&self, app: &App, group: ChangeGroup) -> View {
        let label = Text::new(app, group.label().fg(theme::MUTED).bold())
            .bg(theme::BG)
            .wrap(WrapMode::None)
            .truncate(true)
            .grow(1.0)
            .shrink(1.0)
            .selectable(false);

        let (btn_text, btn_color) = match group {
            ChangeGroup::Staged => ("−all", theme::GIT_DEL),
            ChangeGroup::Unstaged | ChangeGroup::Untracked => ("+all", theme::GIT_ADD),
        };

        let action_btn = Text::new(app, btn_text.fg(btn_color).bold())
            .bg(theme::BG)
            .shrink(0.0)
            .wrap(WrapMode::None)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        let on_focus = Rc::clone(&self.callbacks.on_focus);
        let on_stage_all = Rc::clone(&self.callbacks.on_stage_all);
        let on_unstage_all = Rc::clone(&self.callbacks.on_unstage_all);
        action_btn.on_click(move |cx, _event| {
            cx.stop_propagation();
            on_focus();
            match group {
                ChangeGroup::Staged => on_unstage_all(),
                ChangeGroup::Unstaged | ChangeGroup::Untracked => on_stage_all(),
            }
        });
        action_btn.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .bg(theme::BG)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&label)
            .child(&action_btn)
    }

    fn build_change_row(
        &self,
        app: &App,
        idx: usize,
        item: &ChangedFile,
        selected: bool,
        active: bool,
    ) -> View {
        let row_bg = selection_bg(selected, active);
        let status_color = theme::git_status_color(item.status);
        let path_color = if selected {
            theme::SELECT_FG
        } else {
            theme::FG
        };

        let left = Text::new(
            app,
            vec![
                format!("{} ", item.status).fg(status_color).bold(),
                if selected {
                    item.path.clone().fg(path_color).bold()
                } else {
                    item.path.clone().fg(path_color)
                },
            ],
        )
        .bg(row_bg)
        .grow(1.0)
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true)
        .selectable(false);

        let right = View::new(app)
            .row()
            .shrink(0.0)
            .gap(1)
            .bg(row_bg)
            .align_items(Align::Center);

        if let Some(stats) = stat_spans(item.additions, item.deletions) {
            right.add(
                &Text::new(app, stats)
                    .bg(row_bg)
                    .wrap(WrapMode::None)
                    .shrink(0.0),
            );
        }

        let (stage_glyph, stage_color) = if item.staged {
            ("−", theme::GIT_DEL)
        } else {
            ("+", theme::GIT_ADD)
        };
        let stage_btn = Text::new(app, stage_glyph.fg(stage_color).bold())
            .bg(row_bg)
            .shrink(0.0)
            .wrap(WrapMode::None)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        let path = item.path.clone();
        let next_staged = !item.staged;
        let on_focus_stage = Rc::clone(&self.callbacks.on_focus);
        let on_toggle_stage = Rc::clone(&self.callbacks.on_toggle_stage);
        stage_btn.on_click(move |cx, _event| {
            cx.stop_propagation();
            on_focus_stage();
            on_toggle_stage(path.clone(), next_staged);
        });
        stage_btn.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });
        right.add(&stage_btn);

        let row_view = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .gap(1)
            .bg(row_bg)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&left)
            .child(&right);

        let on_focus = Rc::clone(&self.callbacks.on_focus);
        let on_select = Rc::clone(&self.callbacks.on_select_change);
        row_view.on_click(move |_cx, _event| {
            on_focus();
            on_select(idx);
        });
        row_view.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        row_view
    }

    fn build_commit_row(
        &self,
        app: &App,
        idx: usize,
        commit: &CommitSummary,
        selected: bool,
        active: bool,
    ) -> View {
        let row_bg = selection_bg(selected, active);
        let subject_color = if selected {
            theme::SELECT_FG
        } else {
            theme::FG
        };

        let left = Text::new(
            app,
            vec![
                commit.short_hash.clone().fg(theme::ACCENT).bold(),
                "  ".into(),
                commit.subject.clone().fg(subject_color),
            ],
        )
        .bg(row_bg)
        .grow(1.0)
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true)
        .selectable(false);

        // The pane is narrow (21%); the date is secondary metadata, so only show it
        // when the full short hash + subject still fit beside it.
        let left_len = commit.short_hash.chars().count() + 2 + commit.subject.chars().count();
        let show_date = self.history_content_width() > 0
            && left_len + 1 + commit.date.chars().count() <= self.history_content_width();

        let right = Text::new(app, commit.date.clone().fg(theme::DIM))
            .bg(row_bg)
            .shrink(0.0)
            .wrap(WrapMode::None)
            .selectable(false);

        let mut row_view = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .gap(1)
            .bg(row_bg)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&left);
        if show_date {
            row_view = row_view.child(&right);
        }

        let on_focus = Rc::clone(&self.callbacks.on_focus);
        let on_open = Rc::clone(&self.callbacks.on_open_commit);
        row_view.on_click(move |_cx, _event| {
            on_focus();
            on_open(idx);
        });
        row_view.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        row_view
    }

    fn build_commit_file_row(
        &self,
        app: &App,
        idx: usize,
        file: &CommitFile,
        selected: bool,
        active: bool,
    ) -> View {
        let row_bg = selection_bg(selected, active);
        let status_color = theme::git_status_color(file.status);
        let path_color = if selected {
            theme::SELECT_FG
        } else {
            theme::FG
        };

        let left = Text::new(
            app,
            vec![
                format!("{} ", file.status).fg(status_color).bold(),
                if selected {
                    file.path.clone().fg(path_color).bold()
                } else {
                    file.path.clone().fg(path_color)
                },
            ],
        )
        .bg(row_bg)
        .grow(1.0)
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true)
        .selectable(false);

        let right = View::new(app)
            .row()
            .shrink(0.0)
            .gap(1)
            .bg(row_bg)
            .align_items(Align::Center);

        if let Some(stats) = stat_spans(file.additions, file.deletions) {
            right.add(
                &Text::new(app, stats)
                    .bg(row_bg)
                    .wrap(WrapMode::None)
                    .shrink(0.0),
            );
        }

        let row_view = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .gap(1)
            .bg(row_bg)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&left)
            .child(&right);

        let on_focus = Rc::clone(&self.callbacks.on_focus);
        let on_open = Rc::clone(&self.callbacks.on_open_commit_file);
        row_view.on_click(move |_cx, _event| {
            on_focus();
            on_open(idx);
        });
        row_view.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        row_view
    }

    /// Usable content width of the scroll area (inside the pane's `padding_x(1)` rows).
    fn history_content_width(&self) -> usize {
        let width = self.scroll.wrapper_view().rect().width;
        (width.floor() as usize).saturating_sub(2)
    }

    fn ensure_cursor_visible(&self, visual_row: usize) {
        let viewport_h = self.scroll.wrapper_view().rect().height.floor() as usize;
        if viewport_h == 0 {
            return;
        }
        let scroll_y = self.scroll.scroll_position().1.round().max(0.0) as usize;
        if visual_row < scroll_y {
            self.scroll.scroll_to(0.0, visual_row as f64);
        } else if visual_row >= scroll_y + viewport_h {
            self.scroll.scroll_to(
                0.0,
                visual_row.saturating_add(1).saturating_sub(viewport_h) as f64,
            );
        }
    }
}

fn selection_bg(selected: bool, active: bool) -> Color {
    if !selected {
        theme::BG
    } else if active {
        theme::SELECT_BG
    } else {
        theme::SELECT_INACTIVE_BG
    }
}

/// `+N -M` spans for a changed file, or `None` when the file has no line stats.
fn stat_spans(additions: usize, deletions: usize) -> Option<Vec<Span<'static>>> {
    if additions == 0 && deletions == 0 {
        return None;
    }
    let mut spans: Vec<Span<'static>> = Vec::new();
    if additions > 0 {
        spans.push(format!("+{additions}").fg(theme::GIT_ADD));
    }
    if deletions > 0 {
        if !spans.is_empty() {
            spans.push(" ".into());
        }
        spans.push(format!("-{deletions}").fg(theme::GIT_DEL));
    }
    Some(spans)
}

/// Padding row wrapper used for History detail header rows.
fn header_row(app: &App, text: &Text) -> View {
    View::new(app)
        .row()
        .height(1)
        .width(Length::percent(100.0))
        .padding_x(1)
        .bg(theme::BG)
        .align_items(Align::Center)
        .overflow(Overflow::Hidden)
        .child(text)
}

fn set_tab_label(label: &Text, text: String, is_active: bool) {
    if is_active {
        label.set_text(vec![text.fg(theme::FG).bold()]);
    } else {
        label.set_text(vec![text.fg(theme::MUTED)]);
    }
}

fn update_commit_button_visual(
    button: &View,
    label: &Text,
    total_changes: usize,
    staged_count: usize,
    has_msg: bool,
) {
    let text = if total_changes == 0 {
        "✓ Nothing to commit".to_string()
    } else if staged_count > 0 {
        format!("✓ Commit ({staged_count} staged)")
    } else {
        format!("✓ Stage all & Commit ({total_changes})")
    };

    let enabled = total_changes > 0 && has_msg;
    if enabled {
        button
            .bg(theme::ACCENT)
            .mouse_pointer(MousePointer::POINTER);
        label.set_text(text.fg(theme::ACCENT_FG).bold());
    } else {
        button
            .bg(theme::SURFACE)
            .mouse_pointer(MousePointer::DEFAULT);
        label.set_text(text.fg(theme::MUTED));
    }
}
