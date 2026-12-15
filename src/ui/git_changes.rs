//! Pane [3]: tabbed Git Changes / History pane with a docked Commit box.

use crate::app::{
    ChangeFilter, ChangeRow, ChangeScope, CommitMode, HistoryState, HistoryView, RightMenu,
    RightTab,
};
use crate::git::{CommitDetail, CommitFile, CommitSummary, GitRepo};
use crate::theme;
use opentui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Maximum branch-name characters shown in the Pane [3] branch row.
const BRANCH_DISPLAY_LIMIT: usize = 6;

/// Formats a branch name for the branch row, truncating names longer than
/// [`BRANCH_DISPLAY_LIMIT`] characters with an ellipsis.
fn display_branch_name(branch: &str) -> String {
    if branch.chars().count() > BRANCH_DISPLAY_LIMIT {
        let prefix: String = branch.chars().take(BRANCH_DISPLAY_LIMIT).collect();
        format!("{prefix}…")
    } else {
        branch.to_string()
    }
}

fn branch_is_truncated(branch: &str) -> bool {
    branch.chars().count() > BRANCH_DISPLAY_LIMIT
}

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
    pub on_scope_change: Rc<dyn Fn(ChangeScope)>,
    pub on_filter_change: Rc<dyn Fn(ChangeFilter)>,
    pub on_toggle_menu: Rc<dyn Fn(RightMenu)>,
    pub on_view_diff: Rc<dyn Fn()>,
    pub on_set_group_staged: Rc<dyn Fn(bool, bool)>,
    pub on_toggle_group_collapsed: Rc<dyn Fn(bool)>,
    pub on_toggle_staged_collapsed: Rc<dyn Fn()>,
    pub on_push: Rc<dyn Fn(bool)>,
    pub on_commit_mode_change: Rc<dyn Fn(CommitMode)>,
    pub on_toggle_commit_expanded: Rc<dyn Fn()>,
    pub on_copy_last_hash: Rc<dyn Fn()>,
}

/// Everything Pane [3] needs to paint one frame.
pub struct GitChangesRender<'a> {
    pub git: Option<&'a GitRepo>,
    pub git_cursor: usize,
    pub active: bool,
    pub commit_focused: bool,
    pub right_tab: RightTab,
    pub history: &'a HistoryState,
    pub rows: &'a [ChangeRow],
    pub staged_count: usize,
    pub tracked_count: usize,
    pub untracked_count: usize,
    pub totals: (usize, usize),
    pub change_scope: ChangeScope,
    pub change_filter: ChangeFilter,
    pub commit_mode: CommitMode,
    pub open_menu: Option<RightMenu>,
    pub commit_expanded: bool,
    pub staged_collapsed: bool,
    pub tracked_collapsed: bool,
    pub untracked_collapsed: bool,
}

#[derive(Clone, Copy)]
enum GroupKind {
    Staged,
    Tracked,
    Untracked,
}

/// Persistent widget handle for Pane [3] (Changes / History + Commit box).
pub struct GitChangesPane {
    pub container: View,
    tab_changes: View,
    tab_changes_label: Text,
    tab_history: View,
    tab_history_label: Text,
    toolbar_top: View,
    scope_label: Text,
    scope_chevron: Text,
    filter_btn: Text,
    toolbar_bottom: View,
    view_diff_label: Text,
    stage_main_label: Text,
    stage_chevron: Text,
    menu_panel: View,
    non_git_state: View,
    scroll: ScrollBox,
    branch_row: View,
    branch_label: Text,
    branch_tooltip: View,
    branch_tooltip_label: Text,
    branch_name: Rc<RefCell<String>>,
    branch_hovered: Rc<Cell<bool>>,
    push_label: Text,
    push_chevron: Text,
    commit_box: View,
    commit_input: Textarea,
    commit_expand_btn: Text,
    commit_button: View,
    commit_btn_label: Text,
    commit_chevron: Text,
    last_commit_hash: Text,
    last_commit_subject: Text,
    last_copy_btn: Text,
    counts: Rc<Cell<(usize, usize)>>,
    commit_mode_cell: Rc<Cell<CommitMode>>,
    compact_cell: Rc<Cell<bool>>,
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

        // Toolbar row 1: scope dropdown + status filter.
        let scope_label = Text::new(app, "Uncommitted")
            .fg(theme::FG)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let scope_chevron = Text::new(app, "⌄")
            .fg(theme::MUTED)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let scope_btn = View::new(app)
            .row()
            .shrink(1.0)
            .min_width(0)
            .gap(1)
            .align_items(Align::Center)
            .mouse_pointer(MousePointer::POINTER)
            .child(&scope_label)
            .child(&scope_chevron);

        let filter_btn = Text::new(app, "▽")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        let toolbar_top = View::new(app)
            .row()
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .padding_x(1)
            .bg(theme::BG)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&scope_btn)
            .child(&filter_btn);

        // Toolbar row 2: View Diff + Stage All split button.
        let view_diff_label = Text::new(app, "View Diff")
            .fg(theme::GIT_MOD)
            .wrap(WrapMode::None)
            .truncate(true)
            .shrink(1.0)
            .min_width(0)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        let stage_main_label = Text::new(app, "Stage All")
            .fg(theme::GIT_ADD)
            .bold()
            .selectable(false);
        let stage_main = View::new(app)
            .row()
            .shrink(0.0)
            .child(&stage_main_label)
            .mouse_pointer(MousePointer::POINTER);
        let stage_chevron = Text::new(app, "⌄")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let stage_split = View::new(app)
            .row()
            .shrink(0.0)
            .gap(1)
            .align_items(Align::Center)
            .child(&stage_main)
            .child(&stage_chevron);

        let toolbar_bottom = View::new(app)
            .row()
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .padding_x(1)
            .bg(theme::BG)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&view_diff_label)
            .child(&stage_split);

        // Inline dropdown sheet, rebuilt each frame for the open menu.
        let menu_panel = View::new(app)
            .column()
            .width(Length::percent(100.0))
            .shrink(0.0)
            .bg(theme::SURFACE)
            .border(BorderStyle::Single)
            .border_sides(Sides::TOP | Sides::BOTTOM)
            .border_color(theme::BORDER)
            .visible(false);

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

        // Branch + push row above the commit box.
        let branch_label = Text::new(app, "⎇ main")
            .fg(theme::GIT_ADD)
            .wrap(WrapMode::None)
            .truncate(true)
            .shrink(1.0)
            .min_width(0)
            .selectable(false);
        let branch_name = Rc::new(RefCell::new("main".to_string()));
        let branch_hovered = Rc::new(Cell::new(false));
        let branch_tooltip_label = Text::new(app, "")
            .fg(theme::FG)
            .bg(theme::SURFACE)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);
        let branch_tooltip = View::new(app)
            .row()
            .absolute()
            .position(Edge::Left, 0)
            .position(Edge::Bottom, 1)
            .z_index(100)
            .max_width(Length::percent(100.0))
            .padding_x(1)
            .bg(theme::SURFACE)
            .border(BorderStyle::Rounded)
            .border_color(theme::BORDER)
            .overflow(Overflow::Hidden)
            .visible(false)
            .child(&branch_tooltip_label);
        {
            let tooltip_for_hover = branch_tooltip.clone();
            let branch_for_hover = Rc::clone(&branch_name);
            let hovered_for_hover = Rc::clone(&branch_hovered);
            branch_label.on_hover(move |_cx, is_hovered| {
                hovered_for_hover.set(is_hovered);
                let branch = branch_for_hover.borrow();
                tooltip_for_hover.visible(is_hovered && branch_is_truncated(&branch));
            });
        }
        let push_label = Text::new(app, "↑ 0 Push")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .selectable(false);
        let push_main = View::new(app)
            .row()
            .shrink(0.0)
            .child(&push_label)
            .mouse_pointer(MousePointer::POINTER);
        let push_chevron = Text::new(app, "⌄")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let push_split = View::new(app)
            .row()
            .shrink(0.0)
            .gap(1)
            .align_items(Align::Center)
            .child(&push_main)
            .child(&push_chevron);
        let branch_row = View::new(app)
            .row()
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .padding_x(1)
            .bg(theme::BG)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Visible)
            .child(&branch_label)
            .child(&push_split)
            .child(&branch_tooltip);

        let commit_input = Textarea::new(app)
            .placeholder("Commit message... (Ctrl+Enter)")
            .placeholder_color(theme::MUTED)
            .colors(theme::FG, theme::SURFACE)
            .focused_colors(theme::SELECT_FG, theme::ACCENT_SOFT)
            .cursor_color(theme::ACCENT)
            .height(3)
            .grow(1.0)
            .min_width(0)
            .wrap(WrapMode::Word)
            .bind("ctrl+enter", EditorAction::Submit);

        let commit_expand_btn = Text::new(app, "⤢")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let commit_input_row = View::new(app)
            .row()
            .width(Length::percent(100.0))
            .shrink(0.0)
            .gap(1)
            .align_items(Align::Start)
            .child(&commit_input)
            .child(&commit_expand_btn);

        let commit_btn_label = Text::new(app, "Nothing to commit")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);

        let commit_button = View::new(app)
            .row()
            .height(1)
            .grow(1.0)
            .shrink(1.0)
            .min_width(0)
            .bg(theme::SURFACE)
            .justify(Justify::Center)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&commit_btn_label);

        let commit_chevron = Text::new(app, "⌄")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        let commit_action_row = View::new(app)
            .row()
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .gap(1)
            .align_items(Align::Center)
            .child(&commit_button)
            .child(&commit_chevron);

        let last_commit_hash = Text::new(app, "● (no commits yet)")
            .fg(theme::DIM)
            .height(1)
            .shrink(0.0)
            .wrap(WrapMode::None);

        let last_commit_subject = Text::new(app, "")
            .fg(theme::MUTED)
            .height(1)
            .grow(1.0)
            .shrink(1.0)
            .min_width(0)
            .wrap(WrapMode::None)
            .truncate(true);

        let last_copy_btn = Text::new(app, "Copy")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .bold()
            .selectable(false)
            .visible(false)
            .mouse_pointer(MousePointer::POINTER);
        let last_commit_actions = View::new(app)
            .row()
            .shrink(0.0)
            .align_items(Align::Center)
            .child(&last_copy_btn);

        let last_commit_row = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .gap(1)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&last_commit_hash)
            .child(&last_commit_subject)
            .child(&last_commit_actions);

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
            .child(&commit_input_row)
            .child(&commit_action_row)
            .child(&last_commit_row);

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
            .child(&toolbar_top)
            .child(&toolbar_bottom)
            .child(&menu_panel)
            .child(&non_git_state)
            .child(&scroll)
            .child(&branch_row)
            .child(&commit_box);

        let counts = Rc::new(Cell::new((0usize, 0usize)));
        let commit_mode_cell = Rc::new(Cell::new(CommitMode::Tracked));
        let compact_cell = Rc::new(Cell::new(false));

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
        let mode_for_change = Rc::clone(&commit_mode_cell);
        let compact_for_change = Rc::clone(&compact_cell);
        let btn_for_change = commit_button.clone();
        let label_for_change = commit_btn_label.clone();
        commit_input.on_change(move |_cx, text| {
            let (total, _) = counts_for_change.get();
            update_commit_button_visual(
                &btn_for_change,
                &label_for_change,
                total,
                !text.trim().is_empty(),
                mode_for_change.get(),
                compact_for_change.get(),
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

        // Toolbar split buttons and dropdown triggers.
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_menu = Rc::clone(&callbacks.on_toggle_menu);
            let scope_for_click = scope_btn.clone();
            scope_for_click.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_menu(RightMenu::Scope);
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_menu = Rc::clone(&callbacks.on_toggle_menu);
            filter_btn.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_menu(RightMenu::Filter);
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_view = Rc::clone(&callbacks.on_view_diff);
            view_diff_label.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_view();
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_stage = Rc::clone(&callbacks.on_stage_all);
            stage_main.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_stage();
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_menu = Rc::clone(&callbacks.on_toggle_menu);
            stage_chevron.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_menu(RightMenu::Stage);
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_push = Rc::clone(&callbacks.on_push);
            push_main.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_push(false);
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_menu = Rc::clone(&callbacks.on_toggle_menu);
            push_chevron.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_menu(RightMenu::Push);
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_expand = Rc::clone(&callbacks.on_toggle_commit_expanded);
            commit_expand_btn.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_expand();
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_menu = Rc::clone(&callbacks.on_toggle_menu);
            commit_chevron.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_menu(RightMenu::Commit);
            });
        }
        {
            let on_focus_tb = Rc::clone(&callbacks.on_focus);
            let on_copy = Rc::clone(&callbacks.on_copy_last_hash);
            last_copy_btn.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_tb();
                on_copy();
            });
        }

        Self {
            container,
            tab_changes,
            tab_changes_label,
            tab_history,
            tab_history_label,
            toolbar_top,
            scope_label,
            scope_chevron,
            filter_btn,
            toolbar_bottom,
            view_diff_label,
            stage_main_label,
            stage_chevron,
            menu_panel,
            non_git_state,
            scroll,
            branch_row,
            branch_label,
            branch_tooltip,
            branch_tooltip_label,
            branch_name,
            branch_hovered,
            push_label,
            push_chevron,
            commit_box,
            commit_input,
            commit_expand_btn,
            commit_button,
            commit_btn_label,
            commit_chevron,
            last_commit_hash,
            last_commit_subject,
            last_copy_btn,
            counts,
            commit_mode_cell,
            compact_cell,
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
        let border_color = if view.active || view.commit_focused {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        };
        self.container.border_color(border_color);
        self.commit_mode_cell.set(view.commit_mode);

        let history_active = matches!(view.right_tab, RightTab::History);
        self.render_tabs(app, view.git, view.history, history_active, view.rows.len());

        let Some(git) = view.git else {
            self.non_git_state.visible(true);
            self.scroll.visible(false);
            self.toolbar_top.visible(false);
            self.toolbar_bottom.visible(false);
            self.menu_panel.visible(false);
            self.branch_row.visible(false);
            self.commit_box.visible(false);
            self.counts.set((0, 0));
            return;
        };

        self.non_git_state.visible(false);
        self.scroll.visible(true);
        self.toolbar_top.visible(!history_active);
        self.toolbar_bottom.visible(!history_active);
        self.branch_row.visible(!history_active);
        self.commit_box.visible(!history_active);

        if history_active {
            self.menu_panel.visible(false);
            self.render_history(app, view.history, view.active);
        } else {
            self.menu_panel.visible(view.open_menu.is_some());
            self.render_toolbar(app, git, &view);
            self.render_menu(app, &view);
            self.render_changes(app, git, &view);
        }
    }

    fn render_tabs(
        &self,
        app: &App,
        git: Option<&GitRepo>,
        history: &HistoryState,
        history_active: bool,
        change_count: usize,
    ) {
        let changes_full = match git {
            Some(_) => format!("Changes ({change_count})"),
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

    fn render_toolbar(&self, app: &App, git: &GitRepo, view: &GitChangesRender<'_>) {
        // Pane [3] is ~21% of the terminal; subtract borders and horizontal padding.
        let pane_width = ((app.size().0 as f64 * 0.21).floor() as usize).max(8);
        let inner_width = pane_width.saturating_sub(4);
        let compact = inner_width < 24;
        let show_stats = inner_width >= 16;
        self.compact_cell.set(compact);

        let scope_text = if inner_width < 13 {
            "Scope"
        } else {
            view.change_scope.label()
        };
        self.scope_label.set_text(scope_text.fg(theme::FG));
        self.scope_chevron.set_text(
            if matches!(view.open_menu, Some(RightMenu::Scope)) {
                "⌃"
            } else {
                "⌄"
            }
            .fg(theme::MUTED),
        );

        let filter_active = !matches!(view.change_filter, ChangeFilter::All);
        self.filter_btn.set_text(
            "▽"
                .fg(if filter_active {
                    theme::ACCENT
                } else {
                    theme::MUTED
                })
                .bg(if filter_active {
                    theme::ACCENT_SOFT
                } else {
                    theme::SURFACE
                }),
        );

        let (additions, deletions) = view.totals;
        let has_stats = additions > 0 || deletions > 0;
        let diff_label = match (compact, has_stats && show_stats) {
            (true, false) => "Diff".to_string(),
            (true, true) => format!("Diff +{additions}-{deletions}"),
            (false, false) => "View Diff".to_string(),
            (false, true) => format!("View Diff +{additions} -{deletions}"),
        };
        self.view_diff_label.set_text(diff_label.fg(theme::GIT_MOD));

        self.stage_main_label.set_text(
            if compact { "Stage" } else { "Stage All" }
                .fg(theme::GIT_ADD)
                .bold(),
        );
        self.stage_chevron.set_text(
            if matches!(view.open_menu, Some(RightMenu::Stage)) {
                "⌃"
            } else {
                "⌄"
            }
            .fg(theme::MUTED),
        );

        self.branch_name.borrow_mut().clone_from(&git.branch);
        self.branch_label
            .set_text(format!("⎇ {}", display_branch_name(&git.branch)).fg(theme::GIT_ADD));
        self.branch_tooltip_label
            .set_text(git.branch.clone().fg(theme::FG));
        self.branch_tooltip
            .visible(branch_is_truncated(&git.branch) && self.branch_hovered.get());

        let (push_text, push_color) = if git.upstream.is_some() {
            let color = if git.ahead > 0 {
                theme::GIT_ADD
            } else {
                theme::MUTED
            };
            (format!("↑ {} Push", git.ahead), color)
        } else if compact {
            ("↑ Push".to_string(), theme::GIT_MOD)
        } else {
            ("↑ Publish".to_string(), theme::GIT_MOD)
        };
        self.push_label.set_text(push_text.fg(push_color));
        self.push_chevron.set_text(
            if matches!(view.open_menu, Some(RightMenu::Push)) {
                "⌃"
            } else {
                "⌄"
            }
            .fg(theme::MUTED),
        );

        self.commit_chevron.set_text(
            if matches!(view.open_menu, Some(RightMenu::Commit)) {
                "⌃"
            } else {
                "⌄"
            }
            .fg(theme::MUTED),
        );
        self.commit_expand_btn
            .set_text(if view.commit_expanded { "⤡" } else { "⤢" }.fg(theme::MUTED));
        self.commit_input
            .height(if view.commit_expanded { 8 } else { 3 });
    }

    fn render_menu(&self, app: &App, view: &GitChangesRender<'_>) {
        self.menu_panel.clear();
        let Some(menu) = view.open_menu else {
            return;
        };

        match menu {
            RightMenu::Scope => {
                for scope in [
                    ChangeScope::Uncommitted,
                    ChangeScope::Staged,
                    ChangeScope::Unstaged,
                ] {
                    let on_scope = Rc::clone(&self.callbacks.on_scope_change);
                    self.add_menu_row(
                        app,
                        scope.label(),
                        view.change_scope == scope,
                        Rc::new(move || on_scope(scope)),
                    );
                }
            }
            RightMenu::Filter => {
                for filter in [
                    ChangeFilter::All,
                    ChangeFilter::Modified,
                    ChangeFilter::Added,
                    ChangeFilter::Deleted,
                    ChangeFilter::Untracked,
                ] {
                    let on_filter = Rc::clone(&self.callbacks.on_filter_change);
                    self.add_menu_row(
                        app,
                        filter.label(),
                        view.change_filter == filter,
                        Rc::new(move || on_filter(filter)),
                    );
                }
            }
            RightMenu::Stage => {
                let on_stage = Rc::clone(&self.callbacks.on_stage_all);
                self.add_menu_row(app, "Stage All", false, Rc::new(move || on_stage()));
                let on_unstage = Rc::clone(&self.callbacks.on_unstage_all);
                self.add_menu_row(app, "Unstage All", false, Rc::new(move || on_unstage()));
            }
            RightMenu::Push => {
                let on_push = Rc::clone(&self.callbacks.on_push);
                self.add_menu_row(app, "Push", false, Rc::new(move || on_push(false)));
                let on_publish = Rc::clone(&self.callbacks.on_push);
                self.add_menu_row(
                    app,
                    "Publish branch",
                    false,
                    Rc::new(move || on_publish(true)),
                );
            }
            RightMenu::Commit => {
                for mode in [CommitMode::Tracked, CommitMode::All] {
                    let on_mode = Rc::clone(&self.callbacks.on_commit_mode_change);
                    self.add_menu_row(
                        app,
                        mode.label(),
                        view.commit_mode == mode,
                        Rc::new(move || on_mode(mode)),
                    );
                }
            }
        }
    }

    fn add_menu_row(&self, app: &App, label: &str, checked: bool, action: Rc<dyn Fn()>) {
        let text = Text::new(app, label.fg(theme::FG))
            .bg(theme::SURFACE)
            .wrap(WrapMode::None)
            .truncate(true)
            .grow(1.0)
            .shrink(1.0)
            .min_width(0)
            .selectable(false);

        let check = Text::new(app, if checked { "●" } else { " " })
            .fg(theme::ACCENT)
            .bg(theme::SURFACE)
            .shrink(0.0)
            .selectable(false);

        let on_focus = Rc::clone(&self.callbacks.on_focus);
        let row = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .gap(1)
            .bg(theme::SURFACE)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&text)
            .child(&check);
        row.on_click(move |cx, _event| {
            cx.stop_propagation();
            on_focus();
            action();
        });
        self.menu_panel.add(&row);
    }

    fn render_changes(&self, app: &App, git: &GitRepo, view: &GitChangesRender<'_>) {
        let total = view.rows.len();
        self.counts.set((total, 0));
        let pane_width = ((app.size().0 as f64 * 0.21).floor() as usize).max(8);
        let compact = pane_width.saturating_sub(4) < 24;
        self.compact_cell.set(compact);

        self.commit_box.border_color(if view.commit_focused {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        });

        let has_msg = !self.commit_input.text().trim().is_empty();
        update_commit_button_visual(
            &self.commit_button,
            &self.commit_btn_label,
            total,
            has_msg,
            view.commit_mode,
            compact,
        );

        match &git.last_commit {
            Some(commit) => {
                self.last_commit_hash.set_text(vec![
                    "● ".fg(theme::ACCENT),
                    commit.hash.clone().fg(theme::ACCENT).bold(),
                ]);
                self.last_commit_subject
                    .set_text(commit.subject.clone().fg(theme::MUTED));
            }
            None => {
                self.last_commit_hash
                    .set_text("● (no commits yet)".fg(theme::DIM));
                self.last_commit_subject.set_text("");
            }
        }
        self.last_copy_btn.visible(git.last_commit.is_some());

        self.rendered_detail.set(None);
        self.scroll.clear();
        if view.rows.is_empty() {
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
            } else {
                let empty = View::new(app)
                    .column()
                    .width(Length::percent(100.0))
                    .padding_y(2)
                    .align_items(Align::Center)
                    .child(&Text::new(app, "∅").fg(theme::DIM))
                    .child(&Text::new(app, "No files match this scope/filter").fg(theme::MUTED));
                self.scroll.add(&empty);
            }
            return;
        }

        let staged_rows: Vec<&ChangeRow> = view.rows.iter().filter(|row| row.staged).collect();
        let tracked_rows: Vec<&ChangeRow> = view
            .rows
            .iter()
            .filter(|row| !row.staged && row.tracked)
            .collect();
        let untracked_rows: Vec<&ChangeRow> = view
            .rows
            .iter()
            .filter(|row| !row.staged && !row.tracked)
            .collect();

        let mut cursor_visual_row = 0usize;
        let mut visual_row = 0usize;
        let mut visible_idx = 0usize;

        if view.staged_count > 0 {
            let header = self.build_group_header(
                app,
                GroupKind::Staged,
                view.staged_count,
                &staged_rows,
                view.staged_collapsed,
            );
            self.scroll.add(&header);
            visual_row += 1;

            if !view.staged_collapsed {
                for row in &staged_rows {
                    let selected = visible_idx == view.git_cursor;
                    if selected {
                        cursor_visual_row = visual_row;
                    }
                    let row_view =
                        self.build_change_row(app, visible_idx, row, selected, view.active);
                    self.scroll.add(&row_view);
                    visual_row += 1;
                    visible_idx += 1;
                }
            }
        }

        if view.tracked_count > 0 {
            let header = self.build_group_header(
                app,
                GroupKind::Tracked,
                view.tracked_count,
                &tracked_rows,
                view.tracked_collapsed,
            );
            self.scroll.add(&header);
            visual_row += 1;

            if !view.tracked_collapsed {
                for row in &tracked_rows {
                    let selected = visible_idx == view.git_cursor;
                    if selected {
                        cursor_visual_row = visual_row;
                    }
                    let row_view =
                        self.build_change_row(app, visible_idx, row, selected, view.active);
                    self.scroll.add(&row_view);
                    visual_row += 1;
                    visible_idx += 1;
                }
            }
        }

        if view.untracked_count > 0 {
            let header = self.build_group_header(
                app,
                GroupKind::Untracked,
                view.untracked_count,
                &untracked_rows,
                view.untracked_collapsed,
            );
            self.scroll.add(&header);
            visual_row += 1;

            if !view.untracked_collapsed {
                for row in &untracked_rows {
                    let selected = visible_idx == view.git_cursor;
                    if selected {
                        cursor_visual_row = visual_row;
                    }
                    let row_view =
                        self.build_change_row(app, visible_idx, row, selected, view.active);
                    self.scroll.add(&row_view);
                    visual_row += 1;
                    visible_idx += 1;
                }
            }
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

    fn build_group_header(
        &self,
        app: &App,
        kind: GroupKind,
        count: usize,
        _rows: &[&ChangeRow],
        collapsed: bool,
    ) -> View {
        let (action_glyph, action_color) = match kind {
            GroupKind::Staged => ("−", theme::MUTED),
            GroupKind::Tracked | GroupKind::Untracked => ("+", theme::GIT_ADD),
        };

        let chevron = if collapsed { "▸" } else { "▾" };
        let name = match kind {
            GroupKind::Staged => "Staged",
            GroupKind::Tracked => "Tracked",
            GroupKind::Untracked => "Untracked",
        };
        let label = Text::new(
            app,
            vec![
                format!("{chevron} ").fg(theme::MUTED),
                name.fg(theme::FG).bold(),
                format!("  {count}").fg(theme::MUTED),
            ],
        )
        .bg(theme::BG)
        .grow(1.0)
        .shrink(1.0)
        .wrap(WrapMode::None)
        .truncate(true)
        .selectable(false);

        let stage_action = Text::new(app, format!(" {action_glyph} ").fg(action_color).bold())
            .bg(theme::SURFACE)
            .shrink(0.0)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        let on_focus_check = Rc::clone(&self.callbacks.on_focus);
        let on_set_group = Rc::clone(&self.callbacks.on_set_group_staged);
        let stage_only = matches!(kind, GroupKind::Staged);
        let is_tracked = matches!(kind, GroupKind::Tracked);
        stage_action.on_click(move |cx, _event| {
            cx.stop_propagation();
            on_focus_check();
            if stage_only {
                on_set_group(true, false);
            } else {
                on_set_group(is_tracked, true);
            }
        });
        stage_action.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        let header = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .bg(theme::BG)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&label)
            .child(&stage_action);

        let on_focus = Rc::clone(&self.callbacks.on_focus);
        let on_toggle_tracked = Rc::clone(&self.callbacks.on_toggle_group_collapsed);
        let on_toggle_staged = Rc::clone(&self.callbacks.on_toggle_staged_collapsed);
        header.on_click(move |_cx, _event| {
            on_focus();
            match kind {
                GroupKind::Staged => on_toggle_staged(),
                GroupKind::Tracked => on_toggle_tracked(true),
                GroupKind::Untracked => on_toggle_tracked(false),
            }
        });
        header.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        header
    }

    fn build_change_row(
        &self,
        app: &App,
        idx: usize,
        row: &ChangeRow,
        selected: bool,
        active: bool,
    ) -> View {
        let row_bg = selection_bg(selected, active);
        let (glyph, status_color) = status_glyph(row.status);
        let path_color = if selected {
            theme::SELECT_FG
        } else {
            theme::FG
        };

        let left = Text::new(
            app,
            vec![
                format!("{glyph} ").fg(status_color).bold(),
                if selected {
                    row.path.clone().fg(path_color).bold()
                } else {
                    row.path.clone().fg(path_color)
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

        if let Some(stats) = stat_spans(row.additions, row.deletions) {
            right.add(
                &Text::new(app, stats)
                    .bg(row_bg)
                    .wrap(WrapMode::None)
                    .shrink(0.0),
            );
        }

        let action_color = if row.staged && !row.partially_staged {
            theme::MUTED
        } else if row.partially_staged {
            theme::GIT_MOD
        } else {
            theme::GIT_ADD
        };
        let stage_action = Text::new(
            app,
            format!(" {} ", row.stage_action()).fg(action_color).bold(),
        )
        .bg(theme::SURFACE)
        .shrink(0.0)
        .selectable(false)
        .mouse_pointer(MousePointer::POINTER);

        let path = row.path.clone();
        let next_stage = !(row.staged && !row.partially_staged);
        let on_focus_stage = Rc::clone(&self.callbacks.on_focus);
        let on_toggle_stage = Rc::clone(&self.callbacks.on_toggle_stage);
        stage_action.on_click(move |cx, _event| {
            cx.stop_propagation();
            on_focus_stage();
            on_toggle_stage(path.clone(), next_stage);
        });
        stage_action.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });
        right.add(&stage_action);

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

fn status_glyph(status: char) -> (&'static str, Color) {
    match status {
        'M' | 'R' => ("⊟", theme::GIT_MOD),
        'A' => ("⊞", theme::GIT_ADD),
        'D' => ("⊠", theme::GIT_DEL),
        '?' => ("⊞", theme::GIT_ADD),
        _ => ("·", theme::MUTED),
    }
}

fn update_commit_button_visual(
    button: &View,
    label: &Text,
    total_changes: usize,
    has_msg: bool,
    mode: CommitMode,
    compact: bool,
) {
    let text = if total_changes == 0 {
        if compact {
            "Nothing".to_string()
        } else {
            "Nothing to commit".to_string()
        }
    } else if compact {
        "Commit".to_string()
    } else {
        mode.label().to_string()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_longer_than_six_chars_are_truncated() {
        assert_eq!(display_branch_name("feature/very-long"), "featur…");
        assert_eq!(display_branch_name("1234567"), "123456…");
        assert_eq!(display_branch_name("ééééééé"), "éééééé…");
    }

    #[test]
    fn branch_names_of_six_chars_or_fewer_are_unchanged() {
        assert_eq!(display_branch_name("main"), "main");
        assert_eq!(display_branch_name("123456"), "123456");
        assert_eq!(display_branch_name(""), "");
    }
}
