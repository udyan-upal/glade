//! Pane [3]: Git Changes list + docked Commit box OpenTUI widget.

use crate::git::{ChangeGroup, ChangedFile, GitRepo};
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
}

/// Persistent widget handle for Pane [3] (Git Changes + Commit box).
pub struct GitChangesPane {
    pub container: View,
    header_title: Text,
    header_count: Text,
    non_git_state: View,
    scroll: ScrollBox,
    commit_box: View,
    commit_input: Textarea,
    commit_button: View,
    commit_btn_label: Text,
    last_commit_text: Text,
    counts: Rc<Cell<(usize, usize)>>,
    callbacks: GitChangesCallbacks,
}

impl GitChangesPane {
    pub fn new(app: &App, callbacks: GitChangesCallbacks) -> Self {
        let header_title = Text::new(app, "")
            .grow(1.0)
            .shrink(1.0)
            .min_width(0)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);
        let header_count = Text::new(app, "—")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .shrink(0.0)
            .selectable(false);

        let header = View::new(app)
            .row()
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .bg(theme::SURFACE)
            .padding_x(1)
            .gap(1)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&header_title)
            .child(&header_count);

        let non_git_state = View::new(app)
            .column()
            .grow(1.0)
            .width(Length::percent(100.0))
            .justify(Justify::Center)
            .align_items(Align::Center)
            .padding_x(1)
            .visible(false)
            .child(&Text::new(app, "∅").fg(theme::DIM).align(Alignment::Center))
            .child(&Text::new(app, "Not a git repository").fg(theme::MUTED).align(Alignment::Center))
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
            .child(&header)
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
            update_commit_button_visual(&btn_for_change, &label_for_change, total, staged, !text.trim().is_empty());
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
            header_title,
            header_count,
            non_git_state,
            scroll,
            commit_box,
            commit_input,
            commit_button,
            commit_btn_label,
            last_commit_text,
            counts,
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

    pub fn render(
        &self,
        app: &App,
        git: Option<&GitRepo>,
        git_cursor: usize,
        active: bool,
        commit_focused: bool,
    ) {
        let border_color = if active || commit_focused {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        };
        self.container.border_color(border_color);

        let title_spans = if active || commit_focused {
            vec![
                "[3]".fg(theme::ACCENT).bold(),
                " Git Changes".fg(theme::FG).bold(),
            ]
        } else {
            vec!["[3]".fg(theme::MUTED), " Git Changes".fg(theme::MUTED)]
        };
        self.header_title.set_text(title_spans);

        let Some(git) = git else {
            self.header_count.set_text("—".fg(theme::MUTED));
            self.non_git_state.visible(true);
            self.scroll.visible(false);
            self.commit_box.visible(false);
            self.counts.set((0, 0));
            return;
        };

        self.non_git_state.visible(false);
        self.scroll.visible(true);
        self.commit_box.visible(true);

        let total = git.changes.len();
        let staged = git.staged_count();
        self.counts.set((total, staged));

        if total == 0 {
            self.header_count.set_text("clean".fg(theme::GIT_ADD));
        } else {
            self.header_count
                .set_text(format!("{total} changed").fg(theme::MUTED));
        }

        self.commit_box
            .border_color(if commit_focused { theme::BORDER_ACTIVE } else { theme::BORDER });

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
        let row_bg = if selected {
            if active {
                theme::SELECT_BG
            } else {
                theme::SELECT_INACTIVE_BG
            }
        } else {
            theme::BG
        };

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

        if item.additions > 0 || item.deletions > 0 {
            let mut stat_spans: Vec<Span<'static>> = Vec::new();
            if item.additions > 0 {
                stat_spans.push(format!("+{}", item.additions).fg(theme::GIT_ADD));
            }
            if item.deletions > 0 {
                if !stat_spans.is_empty() {
                    stat_spans.push(" ".into());
                }
                stat_spans.push(format!("-{}", item.deletions).fg(theme::GIT_DEL));
            }
            right.add(&Text::new(app, stat_spans).bg(row_bg).wrap(WrapMode::None).shrink(0.0));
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
        button.bg(theme::ACCENT).mouse_pointer(MousePointer::POINTER);
        label.set_text(text.fg(theme::ACCENT_FG).bold());
    } else {
        button.bg(theme::SURFACE).mouse_pointer(MousePointer::DEFAULT);
        label.set_text(text.fg(theme::MUTED));
    }
}
