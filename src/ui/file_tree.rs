//! Pane [1]: Files tree OpenTUI widget.

use crate::fs_tree::{FileTree, TreeRow};
use crate::theme;
use opentui::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

/// Callbacks triggered by user interactions inside Pane [1].
pub struct FileTreeCallbacks {
    pub on_focus: Rc<dyn Fn()>,
    /// Triggered when clicking a row (`force_diff = false`) or its Git badge (`force_diff = true`).
    pub on_select_row: Rc<dyn Fn(usize, bool)>,
}

/// Persistent widget handle for Pane [1] (Files).
pub struct FileTreePane {
    pub container: View,
    header_title: Text,
    header_count: Text,
    scroll: ScrollBox,
    callbacks: FileTreeCallbacks,
}

impl FileTreePane {
    pub fn new(app: &App, callbacks: FileTreeCallbacks) -> Self {
        let header_title = Text::new(app, "")
            .grow(1.0)
            .shrink(1.0)
            .min_width(0)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);
        let header_count = Text::new(app, "0 items")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .shrink(0.0)
            .selectable(false);

        let header = View::new(app)
            .row()
            .height(1)
            .shrink(0.0)
            .width(Length::percent(100.0))
            .bg(theme::BG)
            .padding_x(1)
            .gap(1)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .overflow(Overflow::Hidden)
            .child(&header_title)
            .child(&header_count);

        let scroll = ScrollBox::new(app)
            .grow(1.0)
            .width(Length::percent(100.0))
            .axes(false, true)
            .focusable(false)
            .scrollbar_colors(theme::MUTED, theme::SURFACE);

        let container = View::new(app)
            .border(theme::BORDER_STYLE)
            .border_color(theme::BORDER)
            .bg(theme::BG)
            .column()
            .width(Length::percent(20.0))
            .height(Length::percent(100.0))
            .overflow(Overflow::Hidden)
            .child(&header)
            .child(&scroll);

        let on_focus = Rc::clone(&callbacks.on_focus);
        container.on_mouse(move |_cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                on_focus();
            }
        });

        Self {
            container,
            header_title,
            header_count,
            scroll,
            callbacks,
        }
    }

    pub fn render(
        &self,
        app: &App,
        tree: &FileTree,
        git_statuses: &HashMap<String, char>,
        active: bool,
    ) {
        self.container.border_color(if active {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        });

        let title_spans = if active {
            vec![
                "[1]".fg(theme::ACCENT).bold(),
                " Files".fg(theme::ACCENT).bold(),
            ]
        } else {
            vec!["[1]".fg(theme::MUTED), " Files".fg(theme::MUTED)]
        };
        self.header_title.set_text(title_spans);

        let rows = tree.visible_rows(git_statuses);
        self.header_count.set_text(format!("{} items", rows.len()));

        self.scroll.clear();
        if rows.is_empty() {
            let empty = View::new(app)
                .column()
                .width(Length::percent(100.0))
                .padding_y(2)
                .align_items(Align::Center)
                .child(&Text::new(app, "Empty directory").fg(theme::MUTED));
            self.scroll.add(&empty);
            return;
        }

        for (idx, row) in rows.iter().enumerate() {
            let selected = idx == tree.cursor;
            let row_widget = self.build_row(app, idx, row, selected, active);
            self.scroll.add(&row_widget);
        }

        self.ensure_cursor_visible(tree.cursor);
    }

    fn build_row(
        &self,
        app: &App,
        idx: usize,
        row: &TreeRow,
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

        let indent = "  ".repeat(row.depth);
        let glyph = if row.is_dir {
            if row.expanded { "▾ " } else { "▸ " }
        } else {
            "  "
        };

        let mut spans: Vec<Span<'static>> = Vec::with_capacity(3);
        if !indent.is_empty() {
            spans.push(indent.into());
        }
        let glyph_color = if selected {
            theme::SELECT_FG
        } else {
            theme::MUTED
        };
        spans.push(glyph.fg(glyph_color));

        let label = if row.is_dir {
            format!("{}/", row.name)
        } else {
            row.name.clone()
        };
        let label_span = if row.is_dir {
            if selected {
                label.fg(theme::SELECT_FG).bold()
            } else {
                label.fg(theme::ACCENT)
            }
        } else if selected {
            label.fg(theme::SELECT_FG).bold()
        } else {
            label.fg(theme::FG)
        };
        spans.push(label_span);

        let left_text = Text::new(app, spans)
            .bg(row_bg)
            .grow(1.0)
            .shrink(1.0)
            .wrap(WrapMode::None)
            .truncate(true)
            .selectable(false);

        let row_view = View::new(app)
            .row()
            .height(1)
            .width(Length::percent(100.0))
            .padding_x(1)
            .gap(1)
            .bg(row_bg)
            .align_items(Align::Center)
            .justify(Justify::SpaceBetween)
            .overflow(Overflow::Hidden)
            .mouse_pointer(MousePointer::POINTER)
            .child(&left_text);

        if let Some(status) = row.git_status {
            let color = theme::git_status_color(status);
            let badge = Text::new(app, status.to_string().fg(color).bold())
                .bg(row_bg)
                .shrink(0.0)
                .wrap(WrapMode::None)
                .selectable(false)
                .mouse_pointer(MousePointer::POINTER);

            let on_select = Rc::clone(&self.callbacks.on_select_row);
            let on_focus_click = Rc::clone(&self.callbacks.on_focus);
            badge.on_click(move |cx, _event| {
                cx.stop_propagation();
                on_focus_click();
                on_select(idx, true);
            });
            badge.on_mouse(move |cx, event| {
                if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                    cx.stop_propagation();
                }
            });
            row_view.add(&badge);
        }

        let on_focus = Rc::clone(&self.callbacks.on_focus);
        let on_select = Rc::clone(&self.callbacks.on_select_row);
        row_view.on_click(move |_cx, _event| {
            on_focus();
            on_select(idx, false);
        });
        row_view.on_mouse(move |cx, event| {
            if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                cx.stop_propagation();
            }
        });

        row_view
    }

    fn ensure_cursor_visible(&self, cursor: usize) {
        let viewport_h = self.scroll.wrapper_view().rect().height.floor() as usize;
        if viewport_h == 0 {
            return;
        }
        let scroll_y = self.scroll.scroll_position().1.round().max(0.0) as usize;
        if cursor < scroll_y {
            self.scroll.scroll_to(0.0, cursor as f64);
        } else if cursor >= scroll_y + viewport_h {
            self.scroll.scroll_to(
                0.0,
                cursor.saturating_add(1).saturating_sub(viewport_h) as f64,
            );
        }
    }
}
