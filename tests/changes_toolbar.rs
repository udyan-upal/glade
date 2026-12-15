//! End-to-end toolbar interactions for the Changes tab: scope, filter, staging,
//! View Diff, commit mode, push menu, expand, and per-file +/- actions.

use glade::app::AppState;
use glade::ui::mount;
use opentui::testing::{Capture, TestApp};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const PANE_MIN_COL: u16 = 120;

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("glade_toolbar_{name}_{nanos}"));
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

/// One staged (partial) tracked file, one unstaged tracked file, one untracked file.
fn seeded_repo(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    git(&dir, &["init", "-b", "main"]);
    git(&dir, &["config", "user.name", "Test User"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"glade\"\n").unwrap();
    fs::write(dir.join("lib.rs"), "fn lib() {}\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", "seed"]);

    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"glade\"\nversion = \"1\"\n",
    )
    .unwrap();
    git(&dir, &["add", "Cargo.toml"]);
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"glade\"\nversion = \"2\"\n",
    )
    .unwrap();
    fs::write(dir.join("lib.rs"), "fn lib() { let x = 1; }\n").unwrap();
    fs::write(dir.join("highlight.rs"), "pub fn highlight() {}\n").unwrap();
    dir
}

fn mount_repo(dir: &Path) -> TestApp {
    let app = TestApp::new(158, 42);
    mount(&app, AppState::load(dir.to_path_buf()));
    app.render();
    app
}

fn coords(cap: &Capture, needle: &str) -> Option<(u16, u16)> {
    for y in 0..cap.height {
        let line = cap.row(y);
        if let Some(byte_idx) = line.find(needle) {
            let col = line[..byte_idx].chars().count() as u16;
            if col >= PANE_MIN_COL {
                return Some((col, y as u16));
            }
        }
    }
    None
}

fn click(app: &TestApp, needle: &str) {
    let cap = app.render();
    let (x, y) =
        coords(&cap, needle).unwrap_or_else(|| panic!("missing {needle}:\n{}", cap.text()));
    app.click(x, y);
    app.render();
}

/// Click the last `⌄` chevron on the row containing `row_needle`.
fn click_chevron(app: &TestApp, row_needle: &str) {
    let cap = app.render();
    for y in 0..cap.height {
        let line = cap.row(y);
        if line.contains(row_needle)
            && let Some(byte_idx) = line.rfind("⌄")
        {
            let col = line[..byte_idx].chars().count() as u16;
            app.click(col, y as u16);
            app.render();
            return;
        }
    }
    panic!("missing chevron on {row_needle}:\n{}", cap.text());
}

fn click_glyph(app: &TestApp, row_needle: &str, glyph: &str) {
    let cap = app.render();
    for y in 0..cap.height {
        let line = cap.row(y);
        let needle_in_right_pane = line
            .match_indices(row_needle)
            .any(|(byte_idx, _)| line[..byte_idx].chars().count() as u16 >= PANE_MIN_COL);
        if !needle_in_right_pane {
            continue;
        }
        for (byte_idx, _) in line
            .match_indices(glyph)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            let col = line[..byte_idx].chars().count() as u16;
            if col >= PANE_MIN_COL {
                app.click(col, y as u16);
                app.render();
                return;
            }
        }
    }
    panic!("missing {glyph} on {row_needle}:\n{}", cap.text());
}

fn assert_row_action(app: &TestApp, row_needle: &str, action: &str) {
    let screen = app.text();
    let matched = screen
        .lines()
        .filter(|line| line.contains(row_needle))
        .any(|line| {
            let before_border = &line[..line.rfind('│').unwrap_or(line.len())];
            before_border.trim_end().ends_with(action)
        });
    assert!(
        matched,
        "expected {action:?} action on {row_needle:?}:\n{screen}"
    );
}

#[test]
fn scope_filter_and_stage_all_controls() {
    let dir = seeded_repo("scope");
    let app = mount_repo(&dir);

    let initial = app.text();
    assert!(initial.contains("Changes (3)"), "{initial}");
    assert!(initial.contains("Uncommitted"), "{initial}");
    assert!(initial.contains("Staged  1"), "{initial}");
    assert!(initial.contains("Tracked  1"), "{initial}");
    assert!(initial.contains("Untracked  1"), "{initial}");

    // Scope dropdown -> Staged (nothing staged fully yet, but the partial file is in scope).
    click(&app, "Uncommitted");
    let menu = app.text();
    assert!(menu.contains("Unstaged"), "scope menu missing:\n{menu}");
    click(&app, "Staged");
    let staged = app.text();
    assert!(
        staged.contains("Changes (1)"),
        "staged scope should keep the partially staged file:\n{staged}"
    );

    // Back to Uncommitted, then filter to Untracked only.
    click(&app, "Staged");
    click(&app, "Uncommitted");
    click(&app, "▽");
    let filter_menu = app.text();
    assert!(filter_menu.contains("All files"), "{filter_menu}");
    click(&app, "Untracked");
    let filtered = app.text();
    assert!(
        filtered.contains("Changes (1)"),
        "untracked filter should leave one row:\n{filtered}"
    );

    // Reset filter, then Stage All from the toolbar.
    click(&app, "▽");
    click(&app, "All files");
    click(&app, "Stage All");
    assert_row_action(&app, "lib.rs", "−");
    assert_row_action(&app, "highlight.rs", "−");

    // Unstage All via the split-button menu.
    click_chevron(&app, "Stage All");
    click(&app, "Unstage All");
    assert_row_action(&app, "lib.rs", "+");
    assert_row_action(&app, "highlight.rs", "+");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn view_diff_commit_mode_push_menu_and_expand() {
    let dir = seeded_repo("actions");
    let app = mount_repo(&dir);

    // View Diff opens the combined working-tree diff in Pane [2].
    click(&app, "View Diff");
    let diff = app.text();
    assert!(
        diff.contains("[2] Uncommitted Changes"),
        "combined diff should open:\n{diff}"
    );
    assert!(diff.contains("diff --git a/Cargo.toml"), "{diff}");
    assert!(diff.contains("highlight.rs"), "{diff}");

    // Commit split button -> Commit All.
    click_chevron(&app, "Commit Tracked");
    let commit_menu = app.text();
    assert!(commit_menu.contains("Commit All"), "{commit_menu}");
    click(&app, "Commit All");
    let commit_all = app.text();
    assert!(
        commit_all.contains("Commit All"),
        "commit mode should switch:\n{commit_all}"
    );

    // Push split button menu (no upstream -> publish).
    click_chevron(&app, "Publish");
    let push_menu = app.text();
    assert!(push_menu.contains("Publish branch"), "{push_menu}");
    app.press("esc");

    // Expand the commit message box.
    click(&app, "⤢");
    let expanded = app.text();
    assert!(
        expanded.contains("⤡"),
        "expand toggle should flip its icon:\n{expanded}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn group_and_file_stage_buttons_stage() {
    let dir = seeded_repo("stage_buttons");
    let app = mount_repo(&dir);

    // Clicking the Untracked group + button stages only the untracked file,
    // which moves it into the Staged group.
    click_glyph(&app, "Untracked  1", "+");
    let after = app.text();
    assert!(
        after.contains("Staged  2")
            && after.contains("Tracked  1")
            && !after.contains("Untracked  1"),
        "group + should move the untracked file into Staged:\n{after}"
    );

    // Clicking a row + button stages that file (lib.rs is unstaged tracked).
    click_glyph(&app, "lib.rs", "+");
    assert_row_action(&app, "lib.rs", "−");
    assert!(app.text().contains("Staged  3"), "{}", app.text());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn staged_group_lists_and_collapses_staged_files() {
    let dir = seeded_repo("staged_group");
    let app = mount_repo(&dir);

    let initial = app.text();
    assert!(initial.contains("Staged  1"), "{initial}");

    // Collapsing the Staged group hides its files; expanding shows them again.
    click(&app, "Staged  1");
    let collapsed = app.text();
    assert!(collapsed.contains("▸ Staged  1"), "{collapsed}");
    click(&app, "Staged  1");
    let expanded = app.text();
    assert!(expanded.contains("▾ Staged  1"), "{expanded}");

    // A newly staged file joins the Staged group with an unstaged (−) action.
    click_glyph(&app, "lib.rs", "+");
    assert!(app.text().contains("Staged  2"), "{}", app.text());
    assert_row_action(&app, "lib.rs", "−");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn long_branch_name_truncates_and_hover_reveals_full_name() {
    let dir = seeded_repo("branch_hover");
    git(&dir, &["checkout", "-b", "feature/very-long"]);
    let app = mount_repo(&dir);

    let cap = app.render();
    let (x, y) = coords(&cap, "⎇ featur…")
        .unwrap_or_else(|| panic!("missing truncated branch label:\n{}", cap.text()));
    assert!(
        coords(&cap, "feature/very-long").is_none(),
        "full branch name should not appear in Pane [3] before hover:\n{}",
        cap.text()
    );

    // Hovering the truncated label reveals a tooltip with the full branch name.
    app.hover(x + 1, y);
    let hovered = app.render();
    let (full_x, full_y) = coords(&hovered, "feature/very-long").unwrap_or_else(|| {
        panic!(
            "hover tooltip missing full branch name:\n{}",
            hovered.text()
        )
    });
    assert!(
        full_y < y,
        "tooltip should appear near the branch label above it\n{}",
        hovered.text()
    );
    assert!(full_x >= PANE_MIN_COL);

    // Moving the pointer away hides the tooltip again.
    app.hover(5, 5);
    let after = app.render();
    assert!(
        coords(&after, "feature/very-long").is_none(),
        "tooltip should hide after pointer leaves the branch label:\n{}",
        after.text()
    );
    assert!(after.text().contains("⎇ featur…"), "{}", after.text());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn short_branch_name_is_shown_unchanged() {
    let dir = seeded_repo("branch_short");
    let app = mount_repo(&dir);
    let cap = app.render();
    assert!(cap.text().contains("⎇ main"), "{}", cap.text());
    assert!(!cap.text().contains("⎇ mai…"), "{}", cap.text());

    let (x, y) = coords(&cap, "⎇ main").unwrap();
    app.hover(x + 1, y);
    let hovered = app.render();
    assert!(hovered.text().contains("⎇ main"), "{}", hovered.text());
    let _ = fs::remove_dir_all(&dir);
}
