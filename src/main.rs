use opentui::prelude::*;
use repoview::app::AppState;
use std::path::PathBuf;

fn main() -> opentui::Result<()> {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let root = std::fs::canonicalize(&root).unwrap_or(root);

    let app = App::new(AppOptions::default())?;
    let state = AppState::load(root);
    repoview::ui::mount(&app, state);

    app.on_key(|cx, key| {
        if key.matches("q") || key.matches("ctrl+c") {
            cx.quit();
        }
    });
    app.run()
}
