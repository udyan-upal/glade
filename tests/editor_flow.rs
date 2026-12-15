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

    // Clicking another pane blurs the editor but must not auto-save either.
    app.click(5, 15);
    app.render();
    assert_eq!(fs::read_to_string(&file).unwrap(), "hello\nworld\n");
    assert!(app.text().contains("Unsaved changes"));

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

    // Leave clean editor with a single Esc, then use the Edit pill.
    app.press("esc");
    let file_view = app.text();
    assert!(file_view.contains("Clean file"), "{file_view}");
    assert!(!file_view.contains("Editing"), "{file_view}");
    click_text(&app, "Edit");
    let editing_again = app.text();
    assert!(editing_again.contains("Editing"), "{editing_again}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn escape_exits_editor_discarding_unsaved_changes() {
    let dir = temp_dir("dirty_guard");
    let file = dir.join("main.txt");
    fs::write(&file, "one\n").unwrap();

    let app = mount_dir(&dir, 120, 30);
    app.press("e");
    app.type_text("DRAFT ");
    assert!(app.text().contains("Unsaved changes"));

    // Switching modes is still blocked while dirty.
    app.press("d");
    let after_d = app.text();
    assert!(after_d.contains("Unsaved changes"), "{after_d}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");

    // Escape discards the draft immediately and returns to the non-edit view.
    app.press("esc");
    let after_esc = app.text();
    assert!(after_esc.contains("Clean file"), "{after_esc}");
    assert!(!after_esc.contains("Editing"), "{after_esc}");
    assert!(!after_esc.contains("Unsaved changes"), "{after_esc}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");

    // Re-entering edit mode loads the original file, not the discarded draft.
    app.press("e");
    let reentered = app.text();
    assert!(reentered.contains("one"), "{reentered}");
    assert!(!reentered.contains("DRAFT"), "{reentered}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn enter_keeps_line_indentation_and_tab_inserts_four_spaces() {
    let dir = temp_dir("indent_tab");
    let file = dir.join("indent.txt");
    fs::write(&file, "    line one").unwrap();

    let app = mount_dir(&dir, 120, 30);
    app.press("e");
    app.press("end");
    app.press("enter");
    app.type_text("line two");
    click_text(&app, "Save");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "    line one\n    line two"
    );

    // Tab inserts four spaces at the cursor.
    let tab_file = dir.join("tabs.txt");
    fs::write(&tab_file, "").unwrap();
    let tab_app = mount_dir(&dir, 120, 30);
    // Open tabs.txt from the tree if another file auto-opened first.
    if !tab_app.text().contains("[2] tabs.txt") {
        let cap = tab_app.render();
        let (x, y) = find_text_coords(&cap, "tabs.txt").expect("tabs.txt in tree");
        tab_app.click(x, y);
        tab_app.render();
    }
    tab_app.press("e");
    tab_app.press("tab");
    tab_app.type_text("indented");
    click_text(&tab_app, "Save");
    assert_eq!(fs::read_to_string(&tab_file).unwrap(), "    indented");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn escape_from_editor_restores_unified_diff_view() {
    let dir = temp_dir("restore_mode");
    git(&dir, &["init", "-b", "main"]);
    git(&dir, &["config", "user.name", "Test User"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    fs::write(dir.join("lib.rs"), "fn lib() {}\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", "seed"]);
    fs::write(dir.join("lib.rs"), "fn lib() { let x = 1; }\n").unwrap();

    let app = mount_dir(&dir, 140, 36);
    assert!(app.text().contains("Unified Diff"), "{}", app.text());
    app.press("e");
    assert!(app.text().contains("Editing"), "{}", app.text());
    app.type_text("DRAFT ");
    app.press("esc");
    let restored = app.text();
    assert!(restored.contains("Unified Diff"), "{restored}");
    assert!(!restored.contains("DRAFT"), "{restored}");
    assert_eq!(
        fs::read_to_string(dir.join("lib.rs")).unwrap(),
        "fn lib() { let x = 1; }\n"
    );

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

#[test]
fn modified_file_save_updates_stats_and_returns_to_diff() {
    let dir = temp_dir("mod_check");
    git(&dir, &["init", "-b", "main"]);
    git(&dir, &["config", "user.name", "Test User"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    fs::write(dir.join("lib.rs"), "fn lib() {}\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", "seed"]);
    fs::write(dir.join("lib.rs"), "fn lib() { let x = 1; }\n").unwrap();

    let app = mount_dir(&dir, 140, 36);
    let before = app.text();
    assert!(before.contains("Unified Diff"), "{before}");
    assert!(
        before
            .lines()
            .any(|line| line.contains("[2] lib.rs") && line.contains("+1 -1")),
        "{before}"
    );

    app.press("e");
    app.type_text("// edit\n");
    click_text(&app, "Save");
    let saved = app.text();
    assert!(
        saved
            .lines()
            .any(|line| line.contains("[2] lib.rs") && line.contains("+2 -1")),
        "header stats should update immediately after save:\n{saved}"
    );

    app.press("esc");
    let after = app.text();
    assert!(after.contains("Unified Diff"), "{after}");
    assert!(after.contains("// edit"), "{after}");
    assert_eq!(
        fs::read_to_string(dir.join("lib.rs")).unwrap(),
        "// edit\nfn lib() { let x = 1; }\n"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clicking_a_changed_line_enters_editor_like_any_line() {
    let dir = temp_dir("changed_line_edit");
    git(&dir, &["init", "-b", "main"]);
    git(&dir, &["config", "user.name", "Test User"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    fs::write(dir.join("lib.rs"), "fn lib() {}\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", "seed"]);
    fs::write(dir.join("lib.rs"), "fn lib() { let x = 1; }\n").unwrap();

    let app = mount_dir(&dir, 140, 36);
    app.press("d");
    assert!(app.text().contains("Git gutter active"), "{}", app.text());
    click_text(&app, "let x = 1");
    let editing = app.text();
    assert!(editing.contains("Editing"), "{editing}");
    assert_eq!(
        fs::read_to_string(dir.join("lib.rs")).unwrap(),
        "fn lib() { let x = 1; }\n"
    );

    let _ = fs::remove_dir_all(&dir);
}
