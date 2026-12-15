//! Pane [2]: File / VS Code Split Diff / Unified Diff OpenTUI widget.

use crate::app::{ViewMode, ViewerDocument, is_markdown_path};
use crate::diff_model::{
    DiffData, DiffHunk, FileLineMeta, FileLoadResult, LineChange, SplitCell, SplitCellKind,
    TextSegment, UnifiedLine, UnifiedLineKind,
};
use crate::highlight::{self, HighlightedDoc};
use crate::theme;
use opentui::prelude::*;
use opentui::widget::MarkdownColors;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

const EMPTY_FILL_WIDTH: usize = 120;

/// Callbacks triggered by user interactions inside Pane [2].
pub struct ViewerCallbacks {
    pub on_focus: Rc<dyn Fn()>,
    pub on_mode_change: Rc<dyn Fn(ViewMode)>,
    pub on_peek_toggle: Rc<dyn Fn(Option<usize>)>,
    pub on_edit_request: Rc<dyn Fn()>,
    pub on_save_editor: Rc<dyn Fn(String)>,
    pub on_editor_dirty_change: Rc<dyn Fn(bool)>,
    pub on_editor_focus_change: Rc<dyn Fn(bool)>,
}

#[derive(Clone, PartialEq, Eq)]
struct BodySnapshot {
    rel_path: String,
    mode: ViewMode,
    peek_hunk_id: Option<usize>,
    editing: bool,
    content: FileLoadResult,
    diff: Option<DiffData>,
}

impl BodySnapshot {
    fn from_doc(doc: &ViewerDocument, editing: bool) -> Self {
        Self {
            rel_path: doc.rel_path.clone(),
            mode: effective_mode(doc),
            peek_hunk_id: doc.peek_hunk_id,
            editing,
            content: doc.content.clone(),
            diff: doc.diff.clone(),
        }
    }
}

/// Persistent widget handle for Pane [2] (Viewer).
pub struct ViewerPane {
    pub container: View,
    title_text: Text,
    pill_file: Text,
    pill_split: Text,
    pill_unified: Text,
    pill_edit: Text,
    pill_preview: Text,
    sub_header: View,
    editor_host: View,
    editor: Textarea,
    scroll_box: ScrollBox,
    callbacks: ViewerCallbacks,
    has_doc: Rc<Cell<bool>>,
    has_diff: Rc<Cell<bool>>,
    preview_available: Rc<Cell<bool>>,
    editable: Rc<Cell<bool>>,
    editing: Cell<bool>,
    editor_dirty: Rc<Cell<bool>>,
    editor_loaded_path: RefCell<Option<PathBuf>>,
    editor_saved_text: Rc<RefCell<String>>,
    rendered_body: RefCell<Option<Option<BodySnapshot>>>,
}

impl ViewerPane {
    pub fn new(app: &App, callbacks: ViewerCallbacks) -> Self {
        let container = View::new(app)
            .border(theme::BORDER_STYLE)
            .border_color(theme::BORDER)
            .bg(theme::BG)
            .column()
            .grow(1.0)
            .height(Length::percent(100.0))
            .min_width(0);

        let title_text = Text::new(app, "[2] Viewer")
            .fg(theme::MUTED)
            .wrap(WrapMode::None)
            .truncate(true)
            .grow(1.0)
            .shrink(1.0)
            .min_width(0);

        let pill_file = Text::new(app, " File ")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let pill_split = Text::new(app, " Split ")
            .fg(theme::DIM)
            .bg(theme::BG)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let pill_unified = Text::new(app, " Unified ")
            .fg(theme::DIM)
            .bg(theme::BG)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);
        let pill_edit = Text::new(app, " Edit ")
            .fg(theme::DIM)
            .bg(theme::BG)
            .selectable(false)
            .visible(false)
            .mouse_pointer(MousePointer::POINTER);

        let pill_preview = Text::new(app, " Preview ")
            .fg(theme::DIM)
            .bg(theme::BG)
            .selectable(false)
            .visible(false)
            .mouse_pointer(MousePointer::POINTER);

        let switcher = View::new(app)
            .row()
            .shrink(0.0)
            .gap(0)
            .bg(theme::SURFACE)
            .border(BorderStyle::Single)
            .border_sides(Sides::LEFT | Sides::RIGHT)
            .border_color(theme::BORDER)
            .child(&pill_file)
            .child(&pill_split)
            .child(&pill_unified)
            .child(&pill_edit)
            .child(&pill_preview);

        let header = View::new(app)
            .row()
            .width(Length::percent(100.0))
            .height(1)
            .shrink(0.0)
            .padding_x(1)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .gap(1)
            .child(&title_text)
            .child(&switcher);

        let sub_header = View::new(app)
            .row()
            .width(Length::percent(100.0))
            .height(1)
            .shrink(0.0)
            .bg(theme::SURFACE)
            .visible(false);

        let editor = Textarea::new(app)
            .colors(theme::FG, theme::BG)
            .focused_colors(theme::FG, theme::BG)
            .cursor_color(theme::ACCENT)
            .wrap(WrapMode::None)
            .tab_width(4)
            .grow(1.0)
            .width(Length::percent(100.0))
            .height(Length::percent(100.0));
        let editor_host = View::new(app)
            .column()
            .grow(1.0)
            .width(Length::percent(100.0))
            .min_height(0)
            .padding_x(1)
            .bg(theme::BG)
            .overflow(Overflow::Hidden)
            .visible(false)
            .child(&editor);

        let scroll_box = ScrollBox::new(app)
            .grow(1.0)
            .width(Length::percent(100.0))
            .min_height(0)
            .focusable(false)
            .scrollbar_colors(Color::hex(0x737ea6), theme::SURFACE);

        container.add(&header);
        container.add(&sub_header);
        container.add(&editor_host);
        container.add(&scroll_box);

        let has_doc = Rc::new(Cell::new(false));
        let has_diff = Rc::new(Cell::new(false));
        let editable = Rc::new(Cell::new(false));
        let editor_dirty = Rc::new(Cell::new(false));
        let editor_saved_text = Rc::new(RefCell::new(String::new()));

        // Focus Pane [2] on any mouse press inside the container.
        {
            let on_focus = Rc::clone(&callbacks.on_focus);
            container.on_mouse(move |_cx, event| {
                if matches!(event.kind, MouseEventKind::Down(_)) {
                    (on_focus)();
                }
            });
        }

        // Wire mode switcher pill clicks.
        {
            let on_mode = Rc::clone(&callbacks.on_mode_change);
            let has_doc_flag = Rc::clone(&has_doc);
            pill_file.on_click(move |_cx, _ev| {
                if has_doc_flag.get() {
                    (on_mode)(ViewMode::File);
                }
            });
        }
        {
            let on_mode = Rc::clone(&callbacks.on_mode_change);
            let has_doc_flag = Rc::clone(&has_doc);
            let has_diff_flag = Rc::clone(&has_diff);
            pill_split.on_click(move |_cx, _ev| {
                if has_doc_flag.get() && has_diff_flag.get() {
                    (on_mode)(ViewMode::SplitDiff);
                }
            });
        }
        {
            let on_mode = Rc::clone(&callbacks.on_mode_change);
            let has_doc_flag = Rc::clone(&has_doc);
            let has_diff_flag = Rc::clone(&has_diff);
            pill_unified.on_click(move |_cx, _ev| {
                if has_doc_flag.get() && has_diff_flag.get() {
                    (on_mode)(ViewMode::UnifiedDiff);
                }
            });
        }
        {
            let on_edit = Rc::clone(&callbacks.on_edit_request);
            let has_doc_flag = Rc::clone(&has_doc);
            let editable_flag = Rc::clone(&editable);
            pill_edit.on_click(move |_cx, _ev| {
                if has_doc_flag.get() && editable_flag.get() {
                    (on_edit)();
                }
            });
        }

        let preview_available = Rc::new(Cell::new(false));
        {
            let on_mode = Rc::clone(&callbacks.on_mode_change);
            let has_doc_flag = Rc::clone(&has_doc);
            let preview_flag = Rc::clone(&preview_available);
            pill_preview.on_click(move |_cx, _ev| {
                if has_doc_flag.get() && preview_flag.get() {
                    (on_mode)(ViewMode::Preview);
                }
            });
        }
        {
            let saved_for_change = Rc::clone(&editor_saved_text);
            let dirty_for_change = Rc::clone(&editor_dirty);
            let on_dirty = Rc::clone(&callbacks.on_editor_dirty_change);
            editor.on_change(move |_cx, text| {
                let dirty = *saved_for_change.borrow() != text;
                if dirty != dirty_for_change.get() {
                    dirty_for_change.set(dirty);
                    (on_dirty)(dirty);
                }
            });
        }
        {
            let on_focus_editor = Rc::clone(&callbacks.on_editor_focus_change);
            editor.on_focus(move |_cx, focused| {
                (on_focus_editor)(focused);
            });
        }

        Self {
            container,
            title_text,
            pill_file,
            pill_split,
            pill_unified,
            pill_edit,
            pill_preview,
            sub_header,
            editor_host,
            editor,
            scroll_box,
            callbacks,
            has_doc,
            has_diff,
            preview_available,
            editable,
            editing: Cell::new(false),
            editor_dirty,
            editor_loaded_path: RefCell::new(None),
            editor_saved_text,
            rendered_body: RefCell::new(None),
        }
    }

    /// Reflect the app-level editor state before rendering.
    pub fn set_editor_state(&self, editing: bool, dirty: bool) {
        self.editing.set(editing);
        self.editor_dirty.set(dirty);
    }

    pub fn focus_editor(&self) {
        self.editor.focus();
    }

    pub fn is_editor_focused(&self) -> bool {
        self.editor.is_focused()
    }

    pub fn mark_editor_saved(&self, text: &str) {
        *self.editor_saved_text.borrow_mut() = text.to_string();
        self.editor_dirty.set(false);
    }

    pub fn editor_text(&self) -> String {
        self.editor.text()
    }

    /// Insert four spaces at the cursor (Tab in the simple editor).
    pub fn editor_insert_tab(&self) {
        self.editor.insert("    ");
    }

    /// Insert a newline carrying over the current line's leading indentation.
    pub fn editor_insert_newline(&self) {
        let text = self.editor.text();
        let (row, _col) = self.editor.cursor();
        let line = text.split('\n').nth(row as usize).unwrap_or("");
        let indent: String = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        self.editor.insert(format!("\n{indent}"));
    }

    pub fn render(&self, app: &App, doc: Option<&ViewerDocument>, active: bool) {
        self.container.border_color(if active {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        });

        let has_doc = doc.is_some();
        let has_diff = doc.is_some_and(|d| d.diff.is_some());
        let preview_available = doc.is_some_and(|d| {
            is_markdown_path(&d.rel_path) && matches!(d.content, FileLoadResult::Text(_))
        });
        let editable = doc.is_some_and(is_editable_doc);
        let editing = self.editing.get() && editable;
        self.has_doc.set(has_doc);
        self.has_diff.set(has_diff);
        self.preview_available.set(preview_available);
        self.editable.set(editable);

        if editing && let Some(doc) = doc {
            self.sync_editor_document(doc);
        } else if self.editor_loaded_path.borrow().is_some() {
            *self.editor_loaded_path.borrow_mut() = None;
        }
        self.editor_host.visible(editing);
        self.scroll_box.visible(!editing);

        self.render_header(doc, active);
        self.render_pills(doc, editing);
        self.render_sub_header(app, doc, editing);

        let next_snapshot = doc.map(|d| BodySnapshot::from_doc(d, editing));
        let unchanged = self
            .rendered_body
            .borrow()
            .as_ref()
            .is_some_and(|prev| *prev == next_snapshot);
        if unchanged {
            return;
        }
        *self.rendered_body.borrow_mut() = Some(next_snapshot);

        if !editing {
            self.render_body(app, doc);
        }
    }

    fn sync_editor_document(&self, doc: &ViewerDocument) {
        let FileLoadResult::Text(text) = &doc.content else {
            return;
        };
        let path_changed = self
            .editor_loaded_path
            .borrow()
            .as_ref()
            .is_none_or(|p| p != &doc.abs_path);
        if !path_changed {
            return;
        }
        self.editor.set_text(text);
        self.editor.set_cursor_offset(0);
        self.editor.filetype(Some(doc.rel_path.as_str()));
        self.editor
            .syntax_theme(std::sync::Arc::new(highlight::tokyo_ts_theme().clone()));
        *self.editor_saved_text.borrow_mut() = text.clone();
        self.editor_dirty.set(false);
        *self.editor_loaded_path.borrow_mut() = Some(doc.abs_path.clone());
    }

    pub fn scroll_lines(&self, delta: i32) {
        self.scroll_box.scroll_by(0.0, f64::from(delta));
    }

    pub fn scroll_page(&self, down: bool) {
        self.scroll_box.perform(if down {
            ScrollAction::PageDown
        } else {
            ScrollAction::PageUp
        });
    }

    pub fn reset_scroll(&self) {
        self.scroll_box.scroll_to(0.0, 0.0);
    }

    fn render_header(&self, doc: Option<&ViewerDocument>, active: bool) {
        let title_style = if active {
            Style::new().fg(theme::ACCENT).bold()
        } else {
            Style::new().fg(theme::MUTED)
        };

        let Some(doc) = doc else {
            self.title_text
                .set_text(vec![Span::styled("[2] Viewer", title_style)]);
            return;
        };

        let mut spans = vec![Span::styled(format!("[2] {}", doc.rel_path), title_style)];
        if let Some(diff) = &doc.diff {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                format!("+{}", diff.additions),
                Style::new().fg(theme::GIT_ADD),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                format!("-{}", diff.deletions),
                Style::new().fg(theme::GIT_DEL),
            ));
        } else {
            match &doc.content {
                FileLoadResult::Text(text) => {
                    let count = text.lines().count();
                    spans.push(Span::styled(
                        format!("  {count} lines"),
                        Style::new().fg(theme::MUTED),
                    ));
                }
                FileLoadResult::Binary { size } => {
                    spans.push(Span::styled(
                        format!("  binary ({})", format_bytes(*size)),
                        Style::new().fg(theme::MUTED),
                    ));
                }
                FileLoadResult::TooLarge { size } => {
                    spans.push(Span::styled(
                        format!("  too large ({})", format_bytes(*size)),
                        Style::new().fg(theme::MUTED),
                    ));
                }
                FileLoadResult::Error(_) => {
                    spans.push(Span::styled("  error", Style::new().fg(theme::GIT_DEL)));
                }
            }
        }

        self.title_text.set_text(spans);
    }

    fn render_pills(&self, doc: Option<&ViewerDocument>, editing: bool) {
        let mode = doc.map(effective_mode);
        let can_diff = doc.is_some_and(|d| d.diff.is_some());
        let has_doc = doc.is_some();
        let editable = doc.is_some_and(is_editable_doc);
        let preview_available = doc.is_some_and(|d| {
            is_markdown_path(&d.rel_path) && matches!(d.content, FileLoadResult::Text(_))
        });

        style_pill(
            &self.pill_file,
            mode == Some(ViewMode::File) && !editing,
            has_doc,
        );
        style_pill(
            &self.pill_split,
            mode == Some(ViewMode::SplitDiff),
            can_diff,
        );
        style_pill(
            &self.pill_unified,
            mode == Some(ViewMode::UnifiedDiff),
            can_diff,
        );
        style_pill(&self.pill_edit, editing, editable);
        self.pill_edit.visible(editable);
        style_pill(
            &self.pill_preview,
            mode == Some(ViewMode::Preview),
            preview_available,
        );
        self.pill_preview.visible(preview_available);
    }

    fn render_sub_header(&self, app: &App, doc: Option<&ViewerDocument>, editing: bool) {
        self.sub_header.clear();

        let Some(doc) = doc else {
            self.sub_header.visible(false);
            return;
        };
        if !matches!(doc.content, FileLoadResult::Text(_)) && doc.diff.is_none() {
            self.sub_header.visible(false);
            return;
        }
        // Guardrails take precedence over normal sub-header when file content failed to load as text.
        if !matches!(doc.content, FileLoadResult::Text(_)) {
            self.sub_header.visible(false);
            return;
        }

        self.sub_header.visible(true);
        if editing {
            let dirty = self.editor_dirty.get();
            let msg = if dirty {
                "● Unsaved changes · click Save to write · Esc to discard"
            } else {
                "Editing · click Save to write changes · Esc to exit"
            };
            let msg_color = if dirty { theme::GIT_MOD } else { theme::MUTED };
            let save_label = if dirty {
                " Save ".fg(theme::ACCENT_FG).bg(theme::ACCENT).bold()
            } else {
                " Save ".fg(theme::MUTED).bg(theme::SURFACE).bold()
            };
            let save_btn = Text::new(app, save_label)
                .selectable(false)
                .mouse_pointer(MousePointer::POINTER);
            let editor_for_save = self.editor.clone();
            let on_save = Rc::clone(&self.callbacks.on_save_editor);
            save_btn.on_click(move |cx, _ev| {
                cx.stop_propagation();
                on_save(editor_for_save.text());
            });
            save_btn.on_mouse(move |cx, event| {
                if matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                    cx.stop_propagation();
                }
            });
            let row = View::new(app)
                .row()
                .width(Length::percent(100.0))
                .height(1)
                .padding_x(1)
                .gap(1)
                .justify(Justify::SpaceBetween)
                .align_items(Align::Center)
                .overflow(Overflow::Hidden)
                .child(
                    &Text::new(app, msg)
                        .fg(msg_color)
                        .grow(1.0)
                        .shrink(1.0)
                        .min_width(0)
                        .wrap(WrapMode::None)
                        .truncate(true),
                )
                .child(&save_btn);
            self.sub_header.add(&row);
            return;
        }
        match (effective_mode(doc), doc.diff.as_ref()) {
            (ViewMode::SplitDiff, Some(diff)) => {
                let left_col = View::new(app)
                    .row()
                    .width(Length::percent(50.0))
                    .height(1)
                    .padding_x(1)
                    .justify(Justify::SpaceBetween)
                    .align_items(Align::Center)
                    .overflow(Overflow::Hidden)
                    .gap(1)
                    .child(
                        &Text::new(app, &diff.left_label)
                            .fg(theme::MUTED)
                            .wrap(WrapMode::None)
                            .truncate(true)
                            .grow(1.0)
                            .shrink(1.0)
                            .min_width(0),
                    )
                    .child(
                        &Text::new(app, " Original ")
                            .fg(theme::GIT_DEL)
                            .bg(theme::DIFF_DEL_BG)
                            .shrink(0.0),
                    );

                let right_col = View::new(app)
                    .row()
                    .width(Length::percent(50.0))
                    .height(1)
                    .padding_edge(Edge::Right, 1)
                    .justify(Justify::SpaceBetween)
                    .align_items(Align::Center)
                    .overflow(Overflow::Hidden)
                    .gap(1)
                    .child(&Text::new(app, "│").fg(theme::BORDER).shrink(0.0))
                    .child(
                        &Text::new(app, &diff.right_label)
                            .fg(theme::MUTED)
                            .wrap(WrapMode::None)
                            .truncate(true)
                            .grow(1.0)
                            .shrink(1.0)
                            .min_width(0),
                    )
                    .child(
                        &Text::new(app, " Modified ")
                            .fg(theme::GIT_ADD)
                            .bg(theme::DIFF_ADD_BG)
                            .shrink(0.0),
                    );

                self.sub_header.add(&left_col);
                self.sub_header.add(&right_col);
            }
            (ViewMode::UnifiedDiff, Some(diff)) => {
                let row = View::new(app)
                    .row()
                    .width(Length::percent(100.0))
                    .height(1)
                    .padding_x(1)
                    .gap(1)
                    .justify(Justify::SpaceBetween)
                    .align_items(Align::Center)
                    .overflow(Overflow::Hidden)
                    .child(
                        &Text::new(app, format!("{} → {}", diff.left_label, diff.right_label))
                            .fg(theme::MUTED)
                            .grow(1.0)
                            .shrink(1.0)
                            .min_width(0)
                            .wrap(WrapMode::None)
                            .truncate(true),
                    )
                    .child(
                        &Text::new(app, "Unified Diff")
                            .fg(theme::MUTED)
                            .shrink(0.0)
                            .wrap(WrapMode::None),
                    );
                self.sub_header.add(&row);
            }
            (ViewMode::Preview, _) => {
                self.sub_header.add(
                    &Text::new(app, "Markdown preview · press p to return to source")
                        .fg(theme::MUTED)
                        .padding_x(1)
                        .wrap(WrapMode::None)
                        .truncate(true),
                );
            }
            _ => {
                let editable = is_editable_doc(doc);
                let (msg, show_count) = if doc.abs_path.is_dir() {
                    ("Combined diff · read-only snapshot · r to refresh", false)
                } else if doc.diff.is_some() {
                    if editable {
                        (
                            "Git gutter active · click changed line to peek · click line or e to edit",
                            true,
                        )
                    } else {
                        (
                            "Git gutter active · click changed line to peek · [d] switch",
                            true,
                        )
                    }
                } else if editable {
                    (
                        "Clean file · no uncommitted changes · click line or e to edit",
                        true,
                    )
                } else {
                    ("Clean file · no uncommitted changes", true)
                };
                let mut row = View::new(app)
                    .row()
                    .width(Length::percent(100.0))
                    .height(1)
                    .padding_x(1)
                    .gap(1)
                    .justify(Justify::SpaceBetween)
                    .align_items(Align::Center)
                    .overflow(Overflow::Hidden)
                    .child(
                        &Text::new(app, msg)
                            .fg(theme::MUTED)
                            .grow(1.0)
                            .shrink(1.0)
                            .min_width(0)
                            .wrap(WrapMode::None)
                            .truncate(true),
                    );
                if show_count && let FileLoadResult::Text(text) = &doc.content {
                    let line_count = text.lines().count();
                    row = row.child(
                        &Text::new(app, format!("{line_count} lines"))
                            .fg(theme::MUTED)
                            .shrink(0.0)
                            .wrap(WrapMode::None),
                    );
                }
                self.sub_header.add(&row);
            }
        }
    }

    fn render_body(&self, app: &App, doc: Option<&ViewerDocument>) {
        self.scroll_box.clear();

        let Some(doc) = doc else {
            self.scroll_box.add(&build_centered_notice(
                app,
                "Select a file from [1] Files or [3] Git Changes",
                "Press Enter on a file to inspect source or diff",
                theme::FG,
            ));
            return;
        };

        let text = match &doc.content {
            FileLoadResult::Text(text) => text,
            FileLoadResult::Binary { size } => {
                self.scroll_box.add(&build_centered_notice(
                    app,
                    &format!("Binary file ({})", format_bytes(*size)),
                    "Preview is disabled for binary files",
                    theme::GIT_MOD,
                ));
                return;
            }
            FileLoadResult::TooLarge { size } => {
                self.scroll_box.add(&build_centered_notice(
                    app,
                    &format!("File too large to preview ({})", format_bytes(*size)),
                    "Files over 2 MB are skipped to keep the UI responsive",
                    theme::GIT_MOD,
                ));
                return;
            }
            FileLoadResult::Error(err) => {
                self.scroll_box.add(&build_centered_notice(
                    app,
                    "Unable to open file",
                    err,
                    theme::GIT_DEL,
                ));
                return;
            }
        };

        match (effective_mode(doc), doc.diff.as_ref()) {
            (ViewMode::Preview, _) => {
                self.render_markdown_preview(app, text);
            }
            (ViewMode::SplitDiff, Some(diff)) => {
                self.render_split_diff(app, &doc.rel_path, diff);
            }
            (ViewMode::UnifiedDiff, Some(diff)) => {
                self.render_unified_diff(app, &doc.rel_path, diff);
            }
            _ => self.render_file_view(app, doc, text),
        }
    }

    /// Render a `.md` document with the native Markdown widget (headings, emphasis,
    /// lists, tables, links, fenced code with syntax highlighting, task boxes).
    fn render_markdown_preview(&self, app: &App, text: &str) {
        if text.trim().is_empty() {
            self.scroll_box.add(&build_centered_notice(
                app,
                "Empty Markdown file",
                "Nothing to preview",
                theme::MUTED,
            ));
            return;
        }

        let colors = MarkdownColors {
            text: theme::FG,
            heading: theme::ACCENT,
            emphasis: theme::FG,
            code: theme::GIT_MOD,
            code_bg: theme::SURFACE,
            link: theme::GIT_UNTRACKED,
            quote: theme::MUTED,
            marker: theme::ACCENT,
            rule: theme::BORDER,
        };
        let markdown = Markdown::new(app).colors(colors).set_markdown(text);
        let wrapper = View::new(app)
            .column()
            .width(Length::percent(100.0))
            .padding_x(1)
            .padding_y(1)
            .shrink(0.0)
            .child(&markdown);
        self.scroll_box.add(&wrapper);
    }

    fn render_split_diff(&self, app: &App, rel_path: &str, diff: &DiffData) {
        if diff.split_rows.is_empty() {
            self.scroll_box.add(&build_centered_notice(
                app,
                "No diff lines",
                "Working tree matches HEAD",
                theme::MUTED,
            ));
            return;
        }

        let (left_hl, right_hl) = highlight_diff_sides(rel_path, diff);

        let max_ln = diff
            .split_rows
            .iter()
            .flat_map(|r| [r.left.line_no, r.right.line_no])
            .flatten()
            .max()
            .unwrap_or(1);
        let ln_width = line_number_width(max_ln);

        for row in &diff.split_rows {
            let left_cell =
                build_split_cell(app, rel_path, &row.left, left_hl.as_ref(), ln_width, false);
            let right_cell =
                build_split_cell(app, rel_path, &row.right, right_hl.as_ref(), ln_width, true);
            let row_view = View::new(app)
                .row()
                .width(Length::percent(100.0))
                .height(1)
                .shrink(0.0)
                .child(&left_cell)
                .child(&right_cell);
            self.scroll_box.add(&row_view);
        }
    }

    fn render_unified_diff(&self, app: &App, rel_path: &str, diff: &DiffData) {
        if diff.hunks.is_empty() {
            self.scroll_box.add(&build_centered_notice(
                app,
                "No diff hunks",
                "Working tree matches HEAD",
                theme::MUTED,
            ));
            return;
        }

        let (left_hl, right_hl) = highlight_diff_sides(rel_path, diff);

        let max_ln = diff
            .hunks
            .iter()
            .flat_map(|h| h.lines.iter())
            .flat_map(|l| [l.old_line, l.new_line])
            .flatten()
            .max()
            .unwrap_or(1);
        let ln_width = line_number_width(max_ln);

        for hunk in &diff.hunks {
            let hunk_row = View::new(app)
                .row()
                .width(Length::percent(100.0))
                .height(1)
                .shrink(0.0)
                .bg(theme::DIFF_HUNK_BG)
                .padding_x(1)
                .overflow(Overflow::Hidden)
                .child(
                    &Text::new(app, &hunk.header)
                        .fg(theme::DIFF_HUNK_FG)
                        .wrap(WrapMode::None)
                        .truncate(true),
                );
            self.scroll_box.add(&hunk_row);

            for line in &hunk.lines {
                self.scroll_box.add(&build_unified_line_row(
                    app,
                    rel_path,
                    line,
                    left_hl.as_ref(),
                    right_hl.as_ref(),
                    ln_width,
                    theme::BG,
                ));
            }
        }
    }

    fn render_file_view(&self, app: &App, doc: &ViewerDocument, text: &str) {
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            let (title, sub) = if doc.diff.is_some() {
                (
                    "Deleted or empty working file",
                    "Switch to Split or Unified diff to inspect changes",
                )
            } else {
                ("Empty file", "0 lines")
            };
            self.scroll_box
                .add(&build_centered_notice(app, title, sub, theme::MUTED));
            return;
        }

        let ln_width = line_number_width(lines.len());
        let highlighted = highlight::highlight_document(&doc.rel_path, text);

        let mut meta_by_line: HashMap<usize, &FileLineMeta> = HashMap::new();
        if let Some(diff) = &doc.diff {
            for meta in &diff.file_lines {
                meta_by_line.insert(meta.line_no, meta);
            }
        }

        let mut rendered_peek = false;

        for (idx, raw_line) in lines.iter().enumerate() {
            let line_no = idx + 1;
            let meta = meta_by_line.get(&line_no).copied();
            let change = meta.and_then(|m| m.change);
            let hunk_id = meta.and_then(|m| m.hunk_id);
            let is_peek_open =
                doc.peek_hunk_id.is_some() && hunk_id == doc.peek_hunk_id && change.is_some();

            let (gutter_char, gutter_color) = match change {
                Some(LineChange::Added) => ("┃", theme::GIT_ADD),
                Some(LineChange::Modified) => ("┃", theme::GIT_MOD),
                Some(LineChange::DeletedBelow) => ("┃", theme::GIT_DEL),
                None => (" ", theme::DIM),
            };
            let ln_color = if change.is_some() {
                theme::MUTED
            } else {
                theme::DIM
            };
            let row_bg = if is_peek_open {
                theme::ACCENT_SOFT
            } else {
                theme::BG
            };

            let mut spans = vec![
                Span::styled(gutter_char, Style::new().fg(gutter_color)),
                Span::styled(format!("{line_no:>ln_width$} "), Style::new().fg(ln_color)),
            ];

            if let Some(hl_spans) = highlighted.as_ref().and_then(|hl| hl.line_spans(idx)) {
                spans.extend(hl_spans);
            } else {
                spans.push(Span::styled(
                    raw_line.replace('\t', "    "),
                    Style::new().fg(theme::FG),
                ));
            }

            let line_text = Text::new(app, spans)
                .wrap(WrapMode::None)
                .truncate(true)
                .selectable(hunk_id.is_none());

            let line_row = View::new(app)
                .row()
                .width(Length::percent(100.0))
                .height(1)
                .shrink(0.0)
                .padding_x(1)
                .bg(row_bg)
                .overflow(Overflow::Hidden)
                .child(&line_text);

            if let Some(hid) = hunk_id
                && change.is_some()
            {
                let on_peek = Rc::clone(&self.callbacks.on_peek_toggle);
                let current_peek = doc.peek_hunk_id;
                line_row
                    .mouse_pointer(MousePointer::POINTER)
                    .on_click(move |_cx, _ev| {
                        let next = if current_peek == Some(hid) {
                            None
                        } else {
                            Some(hid)
                        };
                        (on_peek)(next);
                    });
            } else if is_editable_doc(doc) {
                let on_edit = Rc::clone(&self.callbacks.on_edit_request);
                line_row
                    .mouse_pointer(MousePointer::POINTER)
                    .on_click(move |_cx, _ev| {
                        (on_edit)();
                    });
            }

            self.scroll_box.add(&line_row);

            if is_peek_open
                && !rendered_peek
                && let (Some(hid), Some(diff)) = (hunk_id, doc.diff.as_ref())
                && let Some(hunk) = find_hunk(diff, hid)
            {
                rendered_peek = true;
                self.scroll_box
                    .add(&self.build_peek_box(app, &doc.rel_path, diff, hunk));
            }
        }
    }

    fn build_peek_box(&self, app: &App, rel_path: &str, diff: &DiffData, hunk: &DiffHunk) -> View {
        let peek_box = View::new(app)
            .column()
            .border(BorderStyle::Rounded)
            .border_color(theme::BORDER_ACTIVE)
            .bg(theme::DIFF_PEEK_BG)
            .margin_edge(Edge::Left, 2)
            .margin_edge(Edge::Right, 1)
            .shrink(0.0);

        let split_btn = Text::new(app, "[Split Diff]")
            .fg(theme::ACCENT)
            .bg(theme::SURFACE)
            .attributes(Attributes::BOLD)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        {
            let on_peek = Rc::clone(&self.callbacks.on_peek_toggle);
            let on_mode = Rc::clone(&self.callbacks.on_mode_change);
            split_btn.on_click(move |_cx, _ev| {
                (on_peek)(None);
                (on_mode)(ViewMode::SplitDiff);
            });
        }

        let close_btn = Text::new(app, "[Close]")
            .fg(theme::MUTED)
            .bg(theme::SURFACE)
            .selectable(false)
            .mouse_pointer(MousePointer::POINTER);

        {
            let on_peek = Rc::clone(&self.callbacks.on_peek_toggle);
            close_btn.on_click(move |_cx, _ev| {
                (on_peek)(None);
            });
        }

        let actions = View::new(app)
            .row()
            .shrink(0.0)
            .gap(1)
            .child(&split_btn)
            .child(&close_btn);

        let header = View::new(app)
            .row()
            .width(Length::percent(100.0))
            .height(1)
            .shrink(0.0)
            .bg(theme::ACCENT_SOFT)
            .padding_x(1)
            .justify(Justify::SpaceBetween)
            .align_items(Align::Center)
            .gap(1)
            .child(
                &Text::new(app, format!("Git Change Peek · {}", hunk.header))
                    .fg(theme::FG)
                    .wrap(WrapMode::None)
                    .truncate(true)
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(0),
            )
            .child(&actions);

        peek_box.add(&header);

        let max_ln = hunk
            .lines
            .iter()
            .flat_map(|l| [l.old_line, l.new_line])
            .flatten()
            .max()
            .unwrap_or(1);
        let ln_width = line_number_width(max_ln);

        let (left_hl, right_hl) = highlight_diff_sides(rel_path, diff);

        for line in &hunk.lines {
            peek_box.add(&build_unified_line_row(
                app,
                rel_path,
                line,
                left_hl.as_ref(),
                right_hl.as_ref(),
                ln_width,
                theme::DIFF_PEEK_BG,
            ));
        }

        peek_box
    }
}

fn is_editable_doc(doc: &ViewerDocument) -> bool {
    matches!(doc.content, FileLoadResult::Text(_)) && !doc.abs_path.is_dir()
}

fn effective_mode(doc: &ViewerDocument) -> ViewMode {
    if doc.mode == ViewMode::Preview {
        ViewMode::Preview
    } else if doc.diff.is_none() {
        ViewMode::File
    } else {
        doc.mode
    }
}

fn style_pill(pill: &Text, active: bool, enabled: bool) {
    if active {
        pill.fg(theme::ACCENT_FG)
            .bg(theme::ACCENT)
            .attributes(Attributes::BOLD);
    } else if enabled {
        pill.fg(theme::MUTED)
            .bg(theme::SURFACE)
            .attributes(Attributes::NONE);
    } else {
        pill.fg(theme::DIM)
            .bg(theme::SURFACE)
            .attributes(Attributes::DIM);
    }
}

fn build_centered_notice(app: &App, title: &str, subtitle: &str, title_color: Color) -> View {
    View::new(app)
        .column()
        .grow(1.0)
        .width(Length::percent(100.0))
        .justify(Justify::Center)
        .align_items(Align::Center)
        .padding_x(2)
        .gap(1)
        .child(
            &Text::new(app, title)
                .fg(title_color)
                .bold()
                .align(Alignment::Center),
        )
        .child(
            &Text::new(app, subtitle)
                .fg(theme::MUTED)
                .align(Alignment::Center),
        )
}

fn highlight_diff_sides(
    rel_path: &str,
    diff: &DiffData,
) -> (Option<HighlightedDoc>, Option<HighlightedDoc>) {
    let mut left_lines: Vec<String> = Vec::new();
    let mut right_lines: Vec<String> = Vec::new();
    for row in &diff.split_rows {
        if row.left.kind != SplitCellKind::Empty {
            let text: String = row.left.segments.iter().map(|s| s.text.as_str()).collect();
            left_lines.push(text);
        }
        if row.right.kind != SplitCellKind::Empty {
            let text: String = row.right.segments.iter().map(|s| s.text.as_str()).collect();
            right_lines.push(text);
        }
    }

    let left_hl = if left_lines.is_empty() {
        None
    } else {
        let mut joined = left_lines.join("\n");
        joined.push('\n');
        highlight::highlight_document(rel_path, &joined)
    };
    let right_hl = if right_lines.is_empty() {
        None
    } else {
        let mut joined = right_lines.join("\n");
        joined.push('\n');
        highlight::highlight_document(rel_path, &joined)
    };
    (left_hl, right_hl)
}

fn build_split_cell(
    app: &App,
    rel_path: &str,
    cell: &SplitCell,
    hl: Option<&HighlightedDoc>,
    ln_width: usize,
    show_divider: bool,
) -> View {
    let (cell_bg, gutter_bg, ln_fg, sign, sign_fg, word_bg) = match cell.kind {
        SplitCellKind::Context => (
            theme::BG,
            theme::BG,
            theme::DIM,
            "  ",
            theme::DIM,
            theme::BG,
        ),
        SplitCellKind::Added => (
            theme::DIFF_ADD_BG,
            theme::DIFF_ADD_GUTTER_BG,
            theme::GIT_ADD,
            "+ ",
            theme::GIT_ADD,
            theme::DIFF_ADD_WORD_BG,
        ),
        SplitCellKind::Deleted => (
            theme::DIFF_DEL_BG,
            theme::DIFF_DEL_GUTTER_BG,
            theme::GIT_DEL,
            "- ",
            theme::GIT_DEL,
            theme::DIFF_DEL_WORD_BG,
        ),
        SplitCellKind::Empty => (
            theme::DIFF_EMPTY_BG,
            theme::DIFF_EMPTY_BG,
            theme::DIM,
            "  ",
            theme::DIM,
            theme::DIFF_EMPTY_BG,
        ),
    };

    let mut spans: Vec<Span<'static>> = Vec::with_capacity(cell.segments.len() + 4);
    if show_divider {
        spans.push(Span::styled(
            "│",
            Style::new().fg(theme::BORDER).bg(cell_bg),
        ));
    }

    if cell.kind == SplitCellKind::Empty {
        let gutter = format!(" {:>ln_width$} ", "░░");
        spans.push(Span::styled(
            gutter,
            Style::new().fg(theme::DIM).bg(gutter_bg),
        ));
        spans.push(Span::styled(
            "░".repeat(EMPTY_FILL_WIDTH),
            Style::new().fg(theme::DIM),
        ));
    } else {
        let ln_text = cell
            .line_no
            .map_or_else(|| " ".repeat(ln_width), |n| format!("{n:>ln_width$}"));
        spans.push(Span::styled(
            format!(" {ln_text} "),
            Style::new().fg(ln_fg).bg(gutter_bg),
        ));
        let sign_style = if matches!(cell.kind, SplitCellKind::Added | SplitCellKind::Deleted) {
            Style::new().fg(sign_fg).bold()
        } else {
            Style::new().fg(sign_fg)
        };
        spans.push(Span::styled(sign, sign_style));
        push_diff_segments(
            &mut spans,
            rel_path,
            hl,
            cell.line_no,
            &cell.segments,
            cell_bg,
            word_bg,
        );
    }

    View::new(app)
        .row()
        .width(Length::percent(50.0))
        .height(1)
        .bg(cell_bg)
        .overflow(Overflow::Hidden)
        .child(&Text::new(app, spans).wrap(WrapMode::None).truncate(true))
}

fn build_unified_line_row(
    app: &App,
    rel_path: &str,
    line: &UnifiedLine,
    left_hl: Option<&HighlightedDoc>,
    right_hl: Option<&HighlightedDoc>,
    ln_width: usize,
    context_bg: Color,
) -> View {
    let (row_bg, gutter_bg, ln_fg, sign, sign_fg, word_bg) = match line.kind {
        UnifiedLineKind::Context => (
            context_bg,
            context_bg,
            theme::DIM,
            "  ",
            theme::DIM,
            context_bg,
        ),
        UnifiedLineKind::Added => (
            theme::DIFF_ADD_BG,
            theme::DIFF_ADD_GUTTER_BG,
            theme::GIT_ADD,
            "+ ",
            theme::GIT_ADD,
            theme::DIFF_ADD_WORD_BG,
        ),
        UnifiedLineKind::Deleted => (
            theme::DIFF_DEL_BG,
            theme::DIFF_DEL_GUTTER_BG,
            theme::GIT_DEL,
            "- ",
            theme::GIT_DEL,
            theme::DIFF_DEL_WORD_BG,
        ),
    };

    let old_s = line
        .old_line
        .map_or_else(|| " ".repeat(ln_width), |n| format!("{n:>ln_width$}"));
    let new_s = line
        .new_line
        .map_or_else(|| " ".repeat(ln_width), |n| format!("{n:>ln_width$}"));

    let mut spans: Vec<Span<'static>> = Vec::with_capacity(line.segments.len() + 2);
    spans.push(Span::styled(
        format!(" {old_s} {new_s} "),
        Style::new().fg(ln_fg).bg(gutter_bg),
    ));
    let sign_style = if matches!(line.kind, UnifiedLineKind::Added | UnifiedLineKind::Deleted) {
        Style::new().fg(sign_fg).bold()
    } else {
        Style::new().fg(sign_fg)
    };
    spans.push(Span::styled(sign, sign_style));
    let (hl, line_no) = match line.kind {
        UnifiedLineKind::Deleted => (left_hl, line.old_line),
        UnifiedLineKind::Added | UnifiedLineKind::Context => (right_hl, line.new_line),
    };
    push_diff_segments(
        &mut spans,
        rel_path,
        hl,
        line_no,
        &line.segments,
        row_bg,
        word_bg,
    );

    View::new(app)
        .row()
        .width(Length::percent(100.0))
        .height(1)
        .shrink(0.0)
        .bg(row_bg)
        .overflow(Overflow::Hidden)
        .child(&Text::new(app, spans).wrap(WrapMode::None).truncate(true))
}

fn push_diff_segments(
    spans: &mut Vec<Span<'static>>,
    rel_path: &str,
    hl: Option<&HighlightedDoc>,
    line_no: Option<usize>,
    segments: &[TextSegment],
    base_bg: Color,
    word_bg: Color,
) {
    if let Some(styled) =
        hl.and_then(|doc| doc.apply_to_diff_segments(line_no, segments, base_bg, word_bg))
    {
        spans.extend(styled);
    } else if !segments.is_empty() {
        spans.extend(highlight::highlight_diff_segments(
            rel_path, segments, base_bg, word_bg,
        ));
    }
}

fn find_hunk(diff: &DiffData, hunk_id: usize) -> Option<&DiffHunk> {
    diff.hunks
        .iter()
        .find(|h| h.id == hunk_id)
        .or_else(|| diff.hunks.get(hunk_id))
}

fn line_number_width(max_line: usize) -> usize {
    max_line.max(1).to_string().len().max(3)
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64) < MB {
        format!("{:.1} KB", bytes as f64 / KB)
    } else {
        format!("{:.1} MB", bytes as f64 / MB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_model::SplitRow;
    use opentui::testing::{Capture, TestApp};
    use std::cell::RefCell;
    use std::path::PathBuf;

    #[derive(Default)]
    struct RecordedCallbacks {
        focus_count: usize,
        modes: Vec<ViewMode>,
        peeks: Vec<Option<usize>>,
    }

    fn make_pane(app: &App) -> (ViewerPane, Rc<RefCell<RecordedCallbacks>>) {
        let recorded = Rc::new(RefCell::new(RecordedCallbacks::default()));
        let rec_focus = Rc::clone(&recorded);
        let rec_mode = Rc::clone(&recorded);
        let rec_peek = Rc::clone(&recorded);

        let pane = ViewerPane::new(
            app,
            ViewerCallbacks {
                on_focus: Rc::new(move || rec_focus.borrow_mut().focus_count += 1),
                on_mode_change: Rc::new(move |mode| rec_mode.borrow_mut().modes.push(mode)),
                on_peek_toggle: Rc::new(move |hunk| rec_peek.borrow_mut().peeks.push(hunk)),
                on_edit_request: Rc::new(|| {}),
                on_save_editor: Rc::new(|_| {}),
                on_editor_dirty_change: Rc::new(|_| {}),
                on_editor_focus_change: Rc::new(|_| {}),
            },
        );
        app.root().add(&pane.container);
        (pane, recorded)
    }

    fn sample_diff() -> DiffData {
        DiffData {
            left_label: "src/main.rs (HEAD)".into(),
            right_label: "src/main.rs (Working)".into(),
            additions: 2,
            deletions: 1,
            split_rows: vec![
                SplitRow {
                    left: SplitCell {
                        line_no: Some(1),
                        kind: SplitCellKind::Context,
                        segments: vec![TextSegment {
                            text: "fn main() {".into(),
                            emphasized: false,
                        }],
                    },
                    right: SplitCell {
                        line_no: Some(1),
                        kind: SplitCellKind::Context,
                        segments: vec![TextSegment {
                            text: "fn main() {".into(),
                            emphasized: false,
                        }],
                    },
                },
                SplitRow {
                    left: SplitCell {
                        line_no: Some(2),
                        kind: SplitCellKind::Deleted,
                        segments: vec![
                            TextSegment {
                                text: "    let x = ".into(),
                                emphasized: false,
                            },
                            TextSegment {
                                text: "old".into(),
                                emphasized: true,
                            },
                            TextSegment {
                                text: ";".into(),
                                emphasized: false,
                            },
                        ],
                    },
                    right: SplitCell {
                        line_no: Some(2),
                        kind: SplitCellKind::Added,
                        segments: vec![
                            TextSegment {
                                text: "    let x = ".into(),
                                emphasized: false,
                            },
                            TextSegment {
                                text: "new".into(),
                                emphasized: true,
                            },
                            TextSegment {
                                text: ";".into(),
                                emphasized: false,
                            },
                        ],
                    },
                },
                SplitRow {
                    left: SplitCell {
                        line_no: None,
                        kind: SplitCellKind::Empty,
                        segments: vec![],
                    },
                    right: SplitCell {
                        line_no: Some(3),
                        kind: SplitCellKind::Added,
                        segments: vec![TextSegment {
                            text: "    println!(\"{x}\");".into(),
                            emphasized: false,
                        }],
                    },
                },
            ],
            hunks: vec![DiffHunk {
                id: 0,
                header: "@@ -1,2 +1,3 @@ fn main() {".into(),
                lines: vec![
                    UnifiedLine {
                        old_line: Some(1),
                        new_line: Some(1),
                        kind: UnifiedLineKind::Context,
                        segments: vec![TextSegment {
                            text: "fn main() {".into(),
                            emphasized: false,
                        }],
                    },
                    UnifiedLine {
                        old_line: Some(2),
                        new_line: None,
                        kind: UnifiedLineKind::Deleted,
                        segments: vec![
                            TextSegment {
                                text: "    let x = ".into(),
                                emphasized: false,
                            },
                            TextSegment {
                                text: "old".into(),
                                emphasized: true,
                            },
                            TextSegment {
                                text: ";".into(),
                                emphasized: false,
                            },
                        ],
                    },
                    UnifiedLine {
                        old_line: None,
                        new_line: Some(2),
                        kind: UnifiedLineKind::Added,
                        segments: vec![
                            TextSegment {
                                text: "    let x = ".into(),
                                emphasized: false,
                            },
                            TextSegment {
                                text: "new".into(),
                                emphasized: true,
                            },
                            TextSegment {
                                text: ";".into(),
                                emphasized: false,
                            },
                        ],
                    },
                    UnifiedLine {
                        old_line: None,
                        new_line: Some(3),
                        kind: UnifiedLineKind::Added,
                        segments: vec![TextSegment {
                            text: "    println!(\"{x}\");".into(),
                            emphasized: false,
                        }],
                    },
                ],
            }],
            file_lines: vec![
                FileLineMeta {
                    line_no: 1,
                    text: "fn main() {".into(),
                    change: None,
                    hunk_id: None,
                },
                FileLineMeta {
                    line_no: 2,
                    text: "    let x = new;".into(),
                    change: Some(LineChange::Modified),
                    hunk_id: Some(0),
                },
                FileLineMeta {
                    line_no: 3,
                    text: "    println!(\"{x}\");".into(),
                    change: Some(LineChange::Added),
                    hunk_id: Some(0),
                },
                FileLineMeta {
                    line_no: 4,
                    text: "}".into(),
                    change: None,
                    hunk_id: None,
                },
            ],
        }
    }

    fn sample_doc(mode: ViewMode, peek_hunk_id: Option<usize>) -> ViewerDocument {
        ViewerDocument {
            rel_path: "src/main.rs".into(),
            abs_path: PathBuf::from("/tmp/src/main.rs"),
            content: FileLoadResult::Text(
                "fn main() {\n    let x = new;\n    println!(\"{x}\");\n}\n".into(),
            ),
            diff: Some(sample_diff()),
            mode,
            cursor_line: 0,
            peek_hunk_id,
        }
    }

    fn find_text_coords(capture: &Capture, needle: &str) -> Option<(u16, u16)> {
        for y in 0..capture.height {
            let row = capture.row(y);
            if let Some(byte_idx) = row.find(needle) {
                let col = row[..byte_idx].chars().count();
                return Some((col as u16, y as u16));
            }
        }
        None
    }

    #[test]
    fn renders_file_view_with_gutter_and_inline_peek_box() {
        let app = TestApp::new(90, 22);
        let (pane, recorded) = make_pane(&app);

        let doc = sample_doc(ViewMode::File, None);
        pane.render(&app, Some(&doc), true);
        let screen = app.text();
        assert!(screen.contains("[2] src/main.rs"), "{screen}");
        assert!(screen.contains("+2 -1"), "{screen}");
        assert!(
            screen.contains("Git gutter active · click changed line to peek"),
            "{screen}"
        );
        assert!(screen.contains("┃"), "expected gutter bar:\n{screen}");
        assert!(screen.contains("let x = new;"), "{screen}");

        // Clicking a changed line fires on_peek_toggle(Some(0)) and on_focus().
        let cap = app.render();
        let (x, y) = find_text_coords(&cap, "let x = new;").expect("changed line present");
        app.click(x, y);
        assert_eq!(recorded.borrow().focus_count, 1);
        assert_eq!(recorded.borrow().peeks, vec![Some(0)]);

        // Render with peek box open on hunk 0.
        let doc_peek = sample_doc(ViewMode::File, Some(0));
        pane.render(&app, Some(&doc_peek), true);
        let cap_peek = app.render();
        let peek_screen = cap_peek.text();
        assert!(
            peek_screen.contains("Git Change Peek · @@ -1,2 +1,3 @@"),
            "{peek_screen}"
        );
        assert!(peek_screen.contains("[Split Diff]"), "{peek_screen}");
        assert!(peek_screen.contains("[Close]"), "{peek_screen}");
        assert!(peek_screen.contains("let x = old;"), "{peek_screen}");

        // Clicking [Split Diff] closes peek and switches mode to SplitDiff.
        let (sx, sy) = find_text_coords(&cap_peek, "[Split Diff]").expect("[Split Diff] button");
        app.click(sx, sy);
        assert_eq!(recorded.borrow().peeks, vec![Some(0), None]);
        assert_eq!(recorded.borrow().modes, vec![ViewMode::SplitDiff]);

        // Clicking [Close] fires on_peek_toggle(None).
        let (cx, cy) = find_text_coords(&cap_peek, "[Close]").expect("[Close] button");
        app.click(cx, cy);
        assert_eq!(recorded.borrow().peeks, vec![Some(0), None, None]);
    }

    #[test]
    fn renders_split_diff_with_headers_and_empty_cells() {
        let app = TestApp::new(100, 16);
        let (pane, _recorded) = make_pane(&app);

        let doc = sample_doc(ViewMode::SplitDiff, false.then_some(0));
        pane.render(&app, Some(&doc), true);
        let screen = app.text();

        assert!(screen.contains("src/main.rs (HEAD)"), "{screen}");
        assert!(screen.contains("Original"), "{screen}");
        assert!(screen.contains("src/main.rs (Working)"), "{screen}");
        assert!(screen.contains("Modified"), "{screen}");
        assert!(screen.contains("let x = old;"), "{screen}");
        assert!(screen.contains("let x = new;"), "{screen}");
        assert!(
            screen.contains("░░"),
            "expected empty spacer fill:\n{screen}"
        );
    }

    #[test]
    fn renders_unified_diff_with_hunk_headers_and_lines() {
        let app = TestApp::new(90, 16);
        let (pane, _recorded) = make_pane(&app);

        let doc = sample_doc(ViewMode::UnifiedDiff, None);
        pane.render(&app, Some(&doc), false);
        let screen = app.text();

        assert!(
            screen.contains("src/main.rs (HEAD) → src/main.rs (Working)"),
            "{screen}"
        );
        assert!(screen.contains("Unified Diff"), "{screen}");
        assert!(screen.contains("@@ -1,2 +1,3 @@ fn main() {"), "{screen}");
        assert!(screen.contains("-     let x = old;"), "{screen}");
        assert!(screen.contains("+     let x = new;"), "{screen}");
        assert!(screen.contains("+     println!(\"{x}\");"), "{screen}");
    }

    #[test]
    fn renders_empty_binary_too_large_and_error_notices() {
        let app = TestApp::new(80, 14);
        let (pane, _recorded) = make_pane(&app);

        pane.render(&app, None, false);
        let empty = app.text();
        assert!(empty.contains("[2] Viewer"), "{empty}");
        assert!(
            empty.contains("Select a file from [1] Files or [3] Git Changes"),
            "{empty}"
        );

        let binary_doc = ViewerDocument {
            rel_path: "logo.png".into(),
            abs_path: PathBuf::from("/tmp/logo.png"),
            content: FileLoadResult::Binary { size: 4096 },
            diff: None,
            mode: ViewMode::File,
            cursor_line: 0,
            peek_hunk_id: None,
        };
        pane.render(&app, Some(&binary_doc), true);
        let binary = app.text();
        assert!(binary.contains("Binary file (4.0 KB)"), "{binary}");
        assert!(
            binary.contains("Preview is disabled for binary files"),
            "{binary}"
        );

        let large_doc = ViewerDocument {
            rel_path: "dump.json".into(),
            abs_path: PathBuf::from("/tmp/dump.json"),
            content: FileLoadResult::TooLarge {
                size: 3 * 1024 * 1024,
            },
            diff: None,
            mode: ViewMode::File,
            cursor_line: 0,
            peek_hunk_id: None,
        };
        pane.render(&app, Some(&large_doc), true);
        let large = app.text();
        assert!(
            large.contains("File too large to preview (3.0 MB)"),
            "{large}"
        );
        assert!(large.contains("Files over 2 MB are skipped"), "{large}");

        let err_doc = ViewerDocument {
            rel_path: "missing.rs".into(),
            abs_path: PathBuf::from("/tmp/missing.rs"),
            content: FileLoadResult::Error("Permission denied".into()),
            diff: None,
            mode: ViewMode::File,
            cursor_line: 0,
            peek_hunk_id: None,
        };
        pane.render(&app, Some(&err_doc), false);
        let err = app.text();
        assert!(err.contains("Unable to open file"), "{err}");
        assert!(err.contains("Permission denied"), "{err}");
    }

    #[test]
    fn clicking_mode_pills_triggers_callbacks_and_respects_disabled_state() {
        let app = TestApp::new(90, 14);
        let (pane, recorded) = make_pane(&app);

        // Clean file: Split and Unified are disabled.
        let clean_doc = ViewerDocument {
            rel_path: "README.md".into(),
            abs_path: PathBuf::from("/tmp/README.md"),
            content: FileLoadResult::Text("# Hello\n".into()),
            diff: None,
            mode: ViewMode::File,
            cursor_line: 0,
            peek_hunk_id: None,
        };
        pane.render(&app, Some(&clean_doc), false);
        let cap = app.render();
        let (sx, sy) = find_text_coords(&cap, "Split").expect("Split pill");
        let (ux, uy) = find_text_coords(&cap, "Unified").expect("Unified pill");
        let (fx, fy) = find_text_coords(&cap, "File").expect("File pill");

        app.click(sx, sy);
        app.click(ux, uy);
        assert!(
            recorded.borrow().modes.is_empty(),
            "disabled Split/Unified should not fire mode change"
        );
        app.click(fx, fy);
        assert_eq!(recorded.borrow().modes, vec![ViewMode::File]);

        // Diff doc: all 3 pills work.
        recorded.borrow_mut().modes.clear();
        let diff_doc = sample_doc(ViewMode::File, None);
        pane.render(&app, Some(&diff_doc), true);
        let cap = app.render();
        let (sx, sy) = find_text_coords(&cap, "Split").expect("Split pill");
        let (ux, uy) = find_text_coords(&cap, "Unified").expect("Unified pill");
        let (fx, fy) = find_text_coords(&cap, "File").expect("File pill");

        app.click(sx, sy);
        app.click(ux, uy);
        app.click(fx, fy);
        assert_eq!(
            recorded.borrow().modes,
            vec![ViewMode::SplitDiff, ViewMode::UnifiedDiff, ViewMode::File]
        );
    }

    #[test]
    fn markdown_preview_renders_and_preview_pill_is_markdown_only() {
        let app = TestApp::new(100, 28);
        let (pane, recorded) = make_pane(&app);

        let doc = ViewerDocument {
            rel_path: "README.md".into(),
            abs_path: PathBuf::from("/tmp/README.md"),
            content: FileLoadResult::Text("# Hello\n\nSome **bold** body.\n".into()),
            diff: None,
            mode: ViewMode::Preview,
            cursor_line: 1,
            peek_hunk_id: None,
        };
        pane.render(&app, Some(&doc), true);
        let screen = app.text();
        assert!(
            screen.contains("Preview"),
            "preview pill missing:\n{screen}"
        );
        assert!(
            screen.contains("Markdown preview"),
            "preview sub-header missing:\n{screen}"
        );
        assert!(
            screen.contains("Hello"),
            "rendered heading missing:\n{screen}"
        );
        assert!(
            !screen.contains("# Hello"),
            "markdown markers should be concealed:\n{screen}"
        );

        // Clicking the pill requests Preview mode.
        let cap = app.render();
        let (x, y) = find_text_coords(&cap, "Preview").expect("preview pill present");
        app.click(x, y);
        assert_eq!(recorded.borrow().modes, vec![ViewMode::Preview]);

        // The pill is hidden for non-Markdown documents.
        let txt = ViewerDocument {
            rel_path: "notes.txt".into(),
            abs_path: PathBuf::from("/tmp/notes.txt"),
            content: FileLoadResult::Text("hello\n".into()),
            diff: None,
            mode: ViewMode::File,
            cursor_line: 1,
            peek_hunk_id: None,
        };
        pane.render(&app, Some(&txt), true);
        assert!(
            !app.text().contains("Preview"),
            "preview pill must not show for .txt files:\n{}",
            app.text()
        );
    }

    #[test]
    fn scroll_methods_scroll_lines_page_and_reset_preserving_position_on_focus_change() {
        let app = TestApp::new(70, 10);
        let (pane, _recorded) = make_pane(&app);

        let lines: String = (1..=40).map(|i| format!("line {i}\n")).collect();
        let doc = ViewerDocument {
            rel_path: "long.txt".into(),
            abs_path: PathBuf::from("/tmp/long.txt"),
            content: FileLoadResult::Text(lines),
            diff: None,
            mode: ViewMode::File,
            cursor_line: 0,
            peek_hunk_id: None,
        };
        pane.render(&app, Some(&doc), true);
        let top_screen = app.text();
        assert!(top_screen.contains("line 1"), "{top_screen}");
        assert!(!top_screen.contains("line 20"), "{top_screen}");

        pane.scroll_lines(5);
        let scrolled_screen = app.text();
        assert!(scrolled_screen.contains("line 6"), "{scrolled_screen}");

        // Switching active state does not reset scroll position.
        pane.render(&app, Some(&doc), false);
        let unfocused_screen = app.text();
        assert!(unfocused_screen.contains("line 6"), "{unfocused_screen}");

        pane.scroll_page(true);
        let paged_screen = app.text();
        assert!(!paged_screen.contains("line 1\n"), "{paged_screen}");

        pane.reset_scroll();
        let reset_screen = app.text();
        assert!(reset_screen.contains("line 1"), "{reset_screen}");
    }
}
