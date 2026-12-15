//! Simple manual-save editor flows through the live UI.

use glade::app::AppState;
use glade::ui::mount;
use opentui::testing::{Capture, TestApp};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("glade_editor_{name}_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn mount_dir(dir: &Path, width: u16, height: u16) -> TestApp {
    let app = TestApp::new(width, height);
    mount(&app, AppState::load(dir.to_path_buf()));
    app.render();
    app
}

fn find_text_coords(cap: &Capture, needle: &str) -> Option<(u16, u16)> {
    for y in 0..cap.height {
        let line = cap.row(y);
        if let Some(byte_idx) = line.rfind(needle) {
            let col = line[..byte_idx].chars().count() as u16;
            return Some((col, y as u16));
        }
    }
    None
}

fn click_text(app: &TestApp, needle: &str) {
    let cap = app.render();
    let (x, y) = find_text_coords(&cap, needle)
        .unwrap_or_else(|| panic!("missing {needle:?}:\n{}", cap.text()));
    app.click(x, y);
    app.render();
}

#[test]
fn edit_and_manually_click_save_writes_file_only_when_saved() {
    let dir = temp_dir("manual_save");
    let file = dir.join("notes.txt");
    fs::write(&file, "hello\nworld\n").unwrap();

    let app = mount_dir(&dir, 120, 30);
    assert!(app.text().contains("Clean file"), "{}", app.text());
    assert!(
        app.text().contains("Edit"),
        "Edit pill missing:\n{}",
        app.text()
    );

    // Enter editing with `e`; the Save button and editing hint appear.
    app.press("e");
    let editing = app.text();
    assert!(editing.contains("Editing"), "{editing}");
    assert!(editing.contains("Save"), "{editing}");
    assert!(editing.contains("hello"), "{editing}");

    // Type into the editor. The file on disk must stay untouched until Save is clicked.
    app.type_text("EDITED ");
    let dirty = app.text();
    assert!(dirty.contains("Unsaved changes"), "{dirty}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "hello\nworld\n");

    // Blurring the editor must not auto-save either.
    app.press("esc");
    assert_eq!(fs::read_to_string(&file).unwrap(), "hello\nworld\n");

    // Clicking Save writes the draft to disk and clears the dirty state.
    click_text(&app, "Save");
    assert_eq!(fs::read_to_string(&file).unwrap(), "EDITED hello\nworld\n");
    let saved = app.text();
    assert!(
        saved.contains("Editing · click Save to write changes"),
        "{saved}"
    );
    assert!(!saved.contains("Unsaved changes"), "{saved}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clicking_a_file_line_enters_editor_and_edit_pill_works() {
    let dir = temp_dir("click_edit");
    fs::write(dir.join("readme.txt"), "alpha\nbeta\n").unwrap();

    let app = mount_dir(&dir, 120, 30);
    // Clean File view: clicking a regular line enters the editor.
    click_text(&app, "alpha");
    let editing = app.text();
    assert!(editing.contains("Editing"), "{editing}");
    assert!(editing.contains("Save"), "{editing}");

    // Leave clean editor via Esc (first Esc blur, second Esc exits), then use the Edit pill.
    app.press("esc");
    app.press("esc");
    let file_view = app.text();
    assert!(file_view.contains("Clean file"), "{file_view}");
    click_text(&app, "Edit");
    let editing_again = app.text();
    assert!(editing_again.contains("Editing"), "{editing_again}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dirty_editor_blocks_switching_modes_and_discards_nothing_until_saved() {
    let dir = temp_dir("dirty_guard");
    let file = dir.join("main.txt");
    fs::write(&file, "one\n").unwrap();

    let app = mount_dir(&dir, 120, 30);
    app.press("e");
    app.type_text("DRAFT ");
    assert!(app.text().contains("Unsaved changes"));

    // Pressing Esc blurs; pressing Esc again while dirty refuses to leave edit mode.
    app.press("esc");
    app.press("esc");
    let after_esc = app.text();
    assert!(after_esc.contains("DRAFT one"), "{after_esc}");
    assert!(after_esc.contains("Unsaved changes"), "{after_esc}");

    // Trying to switch view mode with `d` is blocked while dirty.
    app.press("d");
    let after_d = app.text();
    assert!(after_d.contains("Unsaved changes"), "{after_d}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");

    // Save then exit cleanly.
    click_text(&app, "Save");
    assert_eq!(fs::read_to_string(&file).unwrap(), "DRAFT one\n");
    app.press("esc");
    app.press("esc");
    assert!(app.text().contains("Clean file"), "{}", app.text());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn editing_a_git_modified_file_works_from_unified_diff_view() {
    let dir = temp_dir("git_edit");
    git(&dir, &["init", "-b", "main"]);
    git(&dir, &["config", "user.name", "Test User"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    fs::write(dir.join("lib.rs"), "fn lib() {}\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", "seed"]);
    fs::write(dir.join("lib.rs"), "fn lib() { let x = 1; }\n").unwrap();

    let app = mount_dir(&dir, 140, 36);
    assert!(app.text().contains("Unified Diff"), "{}", app.text());

    // `e` switches from the unified diff into the working-tree editor.
    app.press("e");
    let editing = app.text();
    assert!(editing.contains("Editing"), "{editing}");
    assert!(editing.contains("let x = 1"), "{editing}");

    app.type_text("// edit\n");
    assert_eq!(
        fs::read_to_string(dir.join("lib.rs")).unwrap(),
        "fn lib() { let x = 1; }\n"
    );
    click_text(&app, "Save");
    assert_eq!(
        fs::read_to_string(dir.join("lib.rs")).unwrap(),
        "// edit\nfn lib() { let x = 1; }\n"
    );

    let _ = fs::remove_dir_all(&dir);
}
