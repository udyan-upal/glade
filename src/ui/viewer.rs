//! Pane [2]: File / VS Code Split Diff / Unified Diff OpenTUI widget.

use crate::app::{ViewMode, ViewerDocument};
use opentui::prelude::*;
use std::rc::Rc;

/// Callbacks triggered by user interactions inside Pane [2].
pub struct ViewerCallbacks {
    pub on_focus: Rc<dyn Fn()>,
    pub on_mode_change: Rc<dyn Fn(ViewMode)>,
    pub on_peek_toggle: Rc<dyn Fn(Option<usize>)>,
}

/// Persistent widget handle for Pane [2] (Viewer).
pub struct ViewerPane {
    pub container: View,
}

impl ViewerPane {
    pub fn new(app: &App, _callbacks: ViewerCallbacks) -> Self {
        let container = View::new(app);
        Self { container }
    }

    pub fn render(&self, _app: &App, _doc: Option<&ViewerDocument>, _active: bool) {}
    pub fn scroll_lines(&self, _delta: i32) {}
    pub fn scroll_page(&self, _down: bool) {}
    pub fn reset_scroll(&self) {}
}
