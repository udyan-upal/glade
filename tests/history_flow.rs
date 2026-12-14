//! End-to-end History tab flows through the public API (`AppState`, `mount`, `TestApp`).

use glade::app::AppState;
use glade::ui::mount;
use opentui::testing::{Capture, TestApp};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const OLD_LINE: &str = "pub const MODE: &str = \"old\";";
const NEW_LINE: &str = "pub const MODE: &str = \"new\";";
const FIRST_SUBJECT: &str = "seed: app skeleton";
const SECOND_SUBJECT: &str = "feat: history tab";

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("glade_history_flow_{name}_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git command");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A real repo with two commits:
/// 1. `src/app.rs` with [`OLD_LINE`]
/// 2. `src/app.rs` with [`NEW_LINE`] plus a new `src/history.rs`
struct SeededRepo {
    dir: PathBuf,
    oldest_short: String,
    newest_short: String,
}

impl Drop for SeededRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn seeded_repo(name: &str) -> SeededRepo {
    let dir = temp_dir(name);
    git(&dir, &["init", "-b", "main"]);
    git(&dir, &["config", "user.name", "Test User"]);
    git(&dir, &["config", "user.email", "test@example.com"]);

    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/app.rs"),
        format!("// app entry\n{OLD_LINE}\n"),
    )
    .unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", FIRST_SUBJECT]);
    let oldest_short = git(&dir, &["log", "-1", "--format=%h"]);

    fs::write(
        dir.join("src/app.rs"),
        format!("// app entry\n{NEW_LINE}\n"),
    )
    .unwrap();
    fs::write(
        dir.join("src/history.rs"),
        "pub fn history() -> &'static str {\n    \"history\"\n}\n",
    )
    .unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-m", SECOND_SUBJECT]);
    let newest_short = git(&dir, &["log", "-1", "--format=%h"]);

    SeededRepo {
        dir,
        oldest_short,
        newest_short,
    }
}

fn mount_repo(repo: &SeededRepo, width: u16, height: u16) -> TestApp {
    let app = TestApp::new(width, height);
    mount(&app, AppState::load(repo.dir.clone()));
    app.render();
    app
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

/// Find `needle` at or after `min_col` (used to target Pane [3] text).
fn find_text_in_cols(cap: &Capture, needle: &str, min_col: u16) -> Option<(u16, u16)> {
    for y in 0..cap.height {
        let line = cap.row(y);
        let mut found = None;
        for (byte_idx, _) in line.match_indices(needle) {
            let col = line[..byte_idx].chars().count() as u16;
            if col >= min_col {
                found = Some((col, y as u16));
            }
        }
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Left edge that separates Pane [3] text from the viewer.
fn right_pane_min_col(cap: &Capture) -> u16 {
    (cap.width as u16) * 4 / 5
}

fn click_history_tab(app: &TestApp) {
    let cap = app.render();
    let (x, y) = find_text_coords(&cap, "History").expect("History tab in Pane [3] header");
    app.click(x, y);
}

fn click_commit_row(app: &TestApp, subject: &str) {
    let cap = app.render();
    let (x, y) = find_text_in_cols(&cap, subject, right_pane_min_col(&cap))
        .unwrap_or_else(|| panic!("commit {subject:?} not in Pane [3]:\n{}", cap.text()));
    app.click(x, y);
}

#[test]
fn clicking_history_tab_shows_newest_commit_subject_and_short_hash() {
    let repo = seeded_repo("tab_click");
    let app = mount_repo(&repo, 158, 40);

    // Changes tab is active first, so the working tree (clean) is shown.
    let before = app.text();
    assert!(before.contains("Working tree clean"), "{before}");
    assert!(!before.contains(FIRST_SUBJECT), "{before}");
    assert!(
        before.contains("History (2)"),
        "History count should be visible without opening the tab:\n{before}"
    );

    click_history_tab(&app);

    let after = app.text();
    assert!(
        after.contains(SECOND_SUBJECT),
        "History tab should list the newest commit subject:\n{after}"
    );
    assert!(
        after.contains(&repo.newest_short),
        "History tab should show the newest short hash {}:\n{after}",
        repo.newest_short
    );
    assert!(
        after.contains(FIRST_SUBJECT),
        "History tab should list the older commit too:\n{after}"
    );
    assert!(
        after.contains(&repo.oldest_short),
        "History tab should show the older short hash {}:\n{after}",
        repo.oldest_short
    );
    assert!(
        !after.contains("Working tree clean"),
        "History tab should replace the Changes list:\n{after}"
    );
}

#[test]
fn clicking_commit_row_opens_detail_and_parent_vs_commit_diff() {
    let repo = seeded_repo("commit_click");
    let app = mount_repo(&repo, 158, 40);

    click_history_tab(&app);
    click_commit_row(&app, SECOND_SUBJECT);

    let detail = app.text();
    assert!(
        detail.contains("files changed"),
        "commit detail should show the files-changed header:\n{detail}"
    );
    assert!(
        detail.contains("src/app.rs"),
        "commit detail should list src/app.rs:\n{detail}"
    );
    assert!(
        detail.contains("src/history.rs"),
        "commit detail should list src/history.rs:\n{detail}"
    );
    assert!(
        detail.contains(OLD_LINE),
        "viewer should show the parent revision line:\n{detail}"
    );
    assert!(
        detail.contains(NEW_LINE),
        "viewer should show the commit revision line:\n{detail}"
    );
}

#[test]
fn clicking_commit_file_row_shows_that_files_commit_diff() {
    let repo = seeded_repo("file_click");
    let app = mount_repo(&repo, 158, 40);

    click_history_tab(&app);
    click_commit_row(&app, SECOND_SUBJECT);

    // Open the newly added file first, then click back to src/app.rs.
    let cap = app.render();
    let (hx, hy) = find_text_in_cols(&cap, "src/history.rs", right_pane_min_col(&cap))
        .expect("src/history.rs row in Pane [3]");
    app.click(hx, hy);
    let history_rs = app.text();
    assert!(
        history_rs.contains("pub fn history"),
        "clicking src/history.rs should show its content:\n{history_rs}"
    );

    let cap = app.render();
    let (ax, ay) = find_text_in_cols(&cap, "src/app.rs", right_pane_min_col(&cap))
        .expect("src/app.rs row in Pane [3]");
    app.click(ax, ay);

    let app_rs = app.text();
    assert!(
        app_rs.contains(NEW_LINE),
        "clicking src/app.rs should show the commit's new line:\n{app_rs}"
    );
    assert!(
        app_rs.contains(OLD_LINE),
        "clicking src/app.rs should show the parent's old line:\n{app_rs}"
    );
}

#[test]
fn keyboard_g_j_enter_esc_g_navigates_history_and_back() {
    let repo = seeded_repo("keyboard");
    let app = mount_repo(&repo, 158, 40);

    // `g` toggles Pane [3] to History and focuses it.
    app.press("g");
    let history = app.text();
    assert!(
        history.contains(SECOND_SUBJECT),
        "g should show the History tab:\n{history}"
    );

    // `j` moves from the newest to the older commit; Enter opens its detail.
    // Both only work if `g` really focused Pane [3].
    app.press("j");
    app.press("enter");
    let detail = app.text();
    assert!(
        detail.contains("file changed") || detail.contains("files changed"),
        "Enter on a commit should open its detail:\n{detail}"
    );
    assert!(
        detail.contains(FIRST_SUBJECT),
        "the older commit's subject should be in the detail header:\n{detail}"
    );
    assert!(
        detail.contains(OLD_LINE),
        "the older commit's added line should be in the viewer:\n{detail}"
    );

    // Esc returns to the commit list.
    app.press("esc");
    let commits = app.text();
    assert!(
        !commits.contains("files changed"),
        "Esc should return to the commit list, not the detail:\n{commits}"
    );
    assert!(commits.contains(SECOND_SUBJECT), "{commits}");
    assert!(commits.contains(FIRST_SUBJECT), "{commits}");

    // `g` toggles back to Changes, with the commit box visible.
    app.press("g");
    let changes = app.text();
    assert!(
        changes.contains("Changes ("),
        "g should return to the Changes tab:\n{changes}"
    );
    assert!(
        changes.contains("Commit message"),
        "commit box should be visible on the Changes tab:\n{changes}"
    );
}

#[test]
fn commit_diff_viewer_is_pinned_across_five_second_auto_refresh() {
    let repo = seeded_repo("pinned");
    let app = mount_repo(&repo, 158, 40);

    click_history_tab(&app);
    click_commit_row(&app, SECOND_SUBJECT);

    let opened = app.text();
    assert!(opened.contains(OLD_LINE), "{opened}");
    assert!(opened.contains(NEW_LINE), "{opened}");

    // The auto-refresh interval fires and must not replace the commit diff.
    app.advance(Duration::from_secs(5));

    let refreshed = app.text();
    assert!(
        refreshed.contains(OLD_LINE),
        "commit diff was replaced by background refresh:\n{refreshed}"
    );
    assert!(
        refreshed.contains(NEW_LINE),
        "commit diff was replaced by background refresh:\n{refreshed}"
    );
    assert!(
        refreshed.contains("files changed"),
        "History detail should survive background refresh:\n{refreshed}"
    );
}

#[test]
fn history_renders_cleanly_at_wide_and_narrow_sizes() {
    let repo = seeded_repo("resize");
    let app = mount_repo(&repo, 158, 40);

    click_history_tab(&app);
    click_commit_row(&app, SECOND_SUBJECT);

    let wide = app.text();
    assert!(
        wide.contains("History (2)"),
        "wide tab label clipped:\n{wide}"
    );
    assert!(
        wide.contains("Changes (0)"),
        "wide tab label clipped:\n{wide}"
    );
    assert!(
        wide.contains("2 files changed"),
        "wide detail clipped:\n{wide}"
    );
    assert!(wide.contains("src/app.rs"), "wide detail clipped:\n{wide}");

    app.resize(100, 28);
    let narrow = app.text();
    for (y, line) in narrow.lines().enumerate() {
        assert!(
            line.chars().count() <= 100,
            "row {y} wider than the terminal: {line:?}"
        );
    }
    assert!(
        narrow.contains("History"),
        "narrow missing History tab:\n{narrow}"
    );
    assert!(
        narrow.contains("Changes"),
        "narrow missing Changes tab:\n{narrow}"
    );
    assert!(
        narrow.contains("files changed"),
        "narrow detail clipped:\n{narrow}"
    );
    assert!(
        narrow.contains("src/app.rs"),
        "narrow file row clipped:\n{narrow}"
    );

    // Switching back to a wide terminal must not panic or lose the tab state.
    app.resize(158, 40);
    let wide_again = app.text();
    assert!(wide_again.contains("History"), "{wide_again}");
    assert!(wide_again.contains("files changed"), "{wide_again}");
}
