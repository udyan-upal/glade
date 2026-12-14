//! End-to-end Markdown preview flow: the eye pill, `p`, and the rendered preview.

use glade::app::AppState;
use glade::ui::mount;
use opentui::testing::{Capture, TestApp};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("glade_markdown_flow_{name}_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn find_text_coords(cap: &Capture, needle: &str) -> Option<(u16, u16)> {
    for y in 0..cap.height {
        let line = cap.row(y);
        if let Some(byte_idx) = line.find(needle) {
            let col = line[..byte_idx].chars().count() as u16;
            return Some((col, y as u16));
        }
    }
    None
}

#[test]
fn pressing_p_previews_markdown_and_the_pill_returns_to_source() {
    let dir = temp_dir("toggle");
    fs::write(
        dir.join("README.md"),
        "# Glade\n\nA **fast** terminal UI.\n\n## Features\n\n- File tree\n- Diffs\n",
    )
    .unwrap();

    let app = TestApp::new(120, 30);
    mount(&app, AppState::load(dir.clone()));
    app.render();

    let source = app.text();
    assert!(source.contains("# Glade"), "expected raw source:\n{source}");
    assert!(
        source.contains("Preview"),
        "preview pill missing:\n{source}"
    );

    // `p` renders the Markdown: heading markers vanish, text stays.
    app.press("p");
    app.render();
    let preview = app.text();
    assert!(
        preview.contains("Markdown preview"),
        "preview sub-header missing:\n{preview}"
    );
    assert!(
        preview.contains("Glade") && !preview.contains("# Glade"),
        "heading should be rendered without markers:\n{preview}"
    );
    assert!(preview.contains("Features"), "body missing:\n{preview}");
    assert!(
        preview.contains("File tree"),
        "list item missing:\n{preview}"
    );

    // Clicking the Preview pill returns to the raw source.
    let cap = app.render();
    let (x, y) = find_text_coords(&cap, "Preview").expect("preview pill present");
    app.click(x, y);
    app.render();
    let back = app.text();
    assert!(
        back.contains("# Glade"),
        "pill click should return to source:\n{back}"
    );
    assert!(!back.contains("Markdown preview"), "{back}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn preview_pill_is_hidden_for_non_markdown_files() {
    let dir = temp_dir("non_md");
    fs::write(dir.join("notes.txt"), "# not markdown\n").unwrap();

    let app = TestApp::new(120, 30);
    mount(&app, AppState::load(dir.clone()));
    app.render();

    let screen = app.text();
    assert!(screen.contains("[2] notes.txt"), "{screen}");
    assert!(
        !screen.contains("Preview"),
        "preview pill must only appear for .md files:\n{screen}"
    );

    // `p` is a no-op for non-Markdown files.
    app.press("p");
    let after = app.text();
    assert!(after.contains("# not markdown"), "{after}");
    assert!(!after.contains("Markdown preview"), "{after}");

    let _ = fs::remove_dir_all(&dir);
}
