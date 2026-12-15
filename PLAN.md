# `glade` — V1 Implementation Plan

A fast, focused terminal UI for browsing any directory or Git repository, inspecting files and VS Code-style diffs, staging changes, and committing directly from the terminal.

```sh
glade .          # open current directory
glade /path/dir  # open a specific directory
glade            # defaults to current directory
```

Visual reference: `prototype.html` (**Boxed** style · **Tokyo Night** theme).

---

## 1. Locked-in Design Spec

### Visual Identity
- **Style:** **Boxed** — crisp 1-cell rounded borders (`╭─╮│╰─╯`) around each of the 3 panes with subtle gaps; active pane border and title highlight in accent blue (`#7aa2f7`).
- **Theme:** **Tokyo Night**

| Token | Hex | Usage |
| --- | --- | --- |
| Background | `#131620` | Terminal & pane canvas |
| Status Bar | `#10121a` | Bottom status bar background |
| Foreground | `#c8d0f5` | Primary text & code |
| Muted / Dim | `#6b7496` / `#404866` | Inactive titles, line numbers, hints |
| Border (inactive / active) | `#272d42` / `#7aa2f7` | Pane frames |
| Selection | `#27314e` (fg `#f0f4ff`) | Active row highlight |
| Accent / Badge | `#7aa2f7` (fg `#0f121a`) | Active tab/mode pill, app badge, primary commit button |
| Git Modified (`M`) | `#e0af68` | Amber badge & gutter bar |
| Git Added (`A`) | `#9ece6a` | Green badge, `+` diff lines, branch name |
| Git Deleted (`D`) | `#f7768e` | Red badge, `-` diff lines |
| Git Untracked (`?`) | `#7dcfff` | Cyan badge & hunk headers |

### 3-Pane Layout (`20% | 59% | 21%` + 1-row Status Bar)

```text
╭─ [1] Files ──── 11 items ─╮╭─ [2] src/main.rs  +6 -2 ── [File|Split|Unified] ─╮╭─ [3] Git Changes 4 changed ─╮
│ ▾ src/                    ││ src/main.rs (HEAD)      │ src/main.rs (Working)  ││ STAGED                  −all│
│   ▾ ui/                   ││ 14 │                    │ 14 │                   ││ A src/git.rs          +17  −│
│     mod.rs                ││ ░░ │ ░░░░░░░░░░░░░░░░░  │ 15 + let root = ...    ││ UNSTAGED                +all│
│     viewer.rs             ││ 15 - let state = new()  │ 16 + let state = load()││ M src/main.rs      +6 -2  +│
│   app.rs                  ││ 16 │                    │ 17 │                   ││ M PLAN.md          +5 -1  +│
│   git.rs                A ││ 17 │ ui::mount(&app);   │ 18 │ ui::mount(&app);  ││ UNTRACKED               +all│
│ ▶ main.rs               M ││                         │                        ││ ? notes.txt            +5  +│
│ .gitignore                ││                         │                        │├─────────────────────────────┤
│ Cargo.toml                ││                         │                        ││ Commit message...           │
│ PLAN.md                 M ││                         │                        ││ [  ✓ Commit (1 staged)   ]  │
│ notes.txt               ? ││                         │                        ││ ● 4e8a1b2 init: scaffold... │
╰───────────────────────────╯╰──────────────────────────────────────────────────╯╰─────────────────────────────╯
 glade  ~/path/to/repo  main             [Tab] pane [j/k] move [d] diff/file [Space] stage [c] commit [q] quit
```

---

## 2. Features & Interactions (V1)

### Pane `[1]` — Files
- Lazy-loaded directory tree (root loads immediately; folders load children on expand).
- Directories sorted before files, alphabetically; skips `.git/` by default.
- Displays Git status badges (`M`, `A`, `D`, `?`) next to changed files.
- **Selecting a file:**
  - Clean file → opens in **File** view in Pane `[2]`.
  - Modified/added/untracked file → opens in **Split Diff** (or user's currently preferred diff mode: Split / Unified).

### Pane `[2]` — Viewer (File · Split Diff · Unified Diff)
- **Default mode:** opening a modified/added/untracked file shows **Unified Diff**; `d` cycles `Unified → File → Split → Unified`.
- **Markdown preview (`.md` only):** a `Preview` pill appears in the header for Markdown files; clicking it (or pressing `p`) renders the working-tree content with headings, emphasis, lists/task boxes, tables, links, and syntax-highlighted fenced code. Clicking again returns to the previous view.
- Header displays active file path, line count or `+N -M` stat, and the **`[ File | Split | Unified ]`** switcher (toggled by clicking or pressing `d`).
- **Split Diff (VS Code style):**
  - Left column: `Original (HEAD)` with red-tinted deletions and inline word-level diff highlights.
  - Right column: `Modified (Working Tree)` with green-tinted additions and inline word-level diff highlights.
  - Aligned rows with muted spacer cells for pure insertions/deletions; added/untracked files show empty left column + green right column.
  - Synchronized vertical scrolling.
- **Unified Diff:**
  - Compact single-column diff with old/new line numbers and `@@` hunk headers (great on narrow terminals).
- **File View:**
  - Syntax-highlighted source (via OpenTUI `Code` + Tree-sitter or fallback plain text) with line numbers.
  - VS Code-style colored left gutter bar (`┃`) on modified/added lines.
  - Pressing `Enter` toggles an inline **Change Peek** showing the hunk's diff (with a quick jump to Split Diff). Clicking any line (changed or clean) enters the simple editor.
- **Simple Editor (`Edit` pill / `e` / click a line):**
  - Edit plain-text files in place with a multiline `Textarea` and syntax highlighting; `Tab` inserts 4 spaces and `Enter` carries over the current line's indentation.
  - Changes stay in memory and are **never auto-saved**; clicking the `Save` button writes the file to disk and refreshes Git status.
  - `Esc` leaves the editor immediately without saving, discards any draft, and restores the previous non-edit view; unsaved changes block switching files or view modes until saved or discarded with `Esc`.
- **Guardrails:**
  - Binary detection (null-byte check in first 8 KB) and max preview size cap (`2 MB`) with a clear notice instead of freezing.

### Pane `[3]` — Changes, History & Commit
- **Tab bar:** `Changes (N) | History` at the top of the pane; `g` toggles tabs (clicking either tab works too).
- **History:**
  - Newest-first commit list (up to 100) with short hash, subject, and relative date (date hides on narrow panes; the full author/date shows in the commit detail).
  - Opening a commit (`Enter` / click) shows its metadata plus `N files changed` and the changed-file list (`git show -s` + `diff-tree --numstat/--name-status`).
  - The commit's first changed file opens in Pane `[2]` as a **parent → commit** Split/Unified diff (`git show <parent>:<path>` vs `git show <commit>:<path>`); selecting another file updates the viewer.
  - The viewer is pinned while showing a commit diff, so the 5s auto-refresh cannot replace it. `Esc` / `←` / `h` returns to the commit list.
  - Re-selecting `History` or auto-refreshing keeps the selected commit by hash; new commits appear in the list automatically.
- **Changes toolbar:**
  - `Uncommitted` scope dropdown: `Uncommitted` (staged + unstaged + untracked), `Staged`, or `Unstaged`.
  - Status filter: `All`, `Modified`, `Added`, `Deleted`, `Untracked`.
  - `View Diff +N -M` opens one combined unified diff for the current scope in Pane `[2]` (untracked files are synthesized as added-file diffs).
  - `Stage All` split button: the main click stages everything; the chevron menu offers `Stage All` / `Unstage All`.
- **Grouped list:** collapsible `Staged` / `Tracked` / `Untracked` sections with counts, merged one row per path, colored square status icons, per-file `+` / `−` staging buttons, and `+N -M` stats. Staged files move into the top `Staged` section; the `Staged` scope in the `Uncommitted` dropdown also filters to them.
- Selecting any item opens its diff in Pane `[2]` and syncs selection in Pane `[1]`.
- **Stage / Unstage:**
  - Toggle single file with `Space`, the row `+`/`−` button, or the section `+`/`−` button.
  - Stage all / Unstage all via `a` / `u` or the `Stage All` split menu.
- **Branch bar:** `⎇ branch` plus an `↑ N Push` split button; when no upstream exists it offers `Publish branch`.
- **Commit Box (docked at bottom of Pane `[3]`):**
  - Multi-line commit message input (`c` to focus, `Esc` to return to navigation) with a `⤢` expand toggle.
  - Primary **`Commit Tracked`** / **`Commit All`** split button (tracked-only by default; the menu switches mode). Submits staged changes, or stages tracked/all first when nothing is staged yet.
  - Latest commit line with a `Copy` button for the commit hash.
  - 1-line **latest commit** preview (`● <short-hash> <subject>` via `git log -1 --format="%h %s"`).
- **Non-Git Directory Mode:**
  - Hides the commit box and shows a clean `"Not a git repository"` empty state in Pane `[3]`.
  - File browsing and File viewing work normally with no errors.

### Keybindings

| Key | Scope | Action |
| --- | --- | --- |
| `Tab` / `Shift+Tab` or `1` `2` `3` | Global | Switch active pane |
| `j` / `k` or `↓` / `↑` | Active pane | Move cursor (Files / Changes / History) or scroll (Viewer) |
| `Ctrl+d` / `Ctrl+u` or `PgDn` / `PgUp` | Active pane | Half-page / page scroll |
| `Enter` | Files / Changes / History / Viewer | Toggle folder, open file/diff, open commit or commit file, or peek hunk in File view |
| `h` / `l` or `←` / `→` | Files / History | Collapse / expand folder, or leave a commit detail |
| `d` | Global | Cycle viewer mode: `Split → Unified → File` |
| `e` | Viewer (text files) | Enter the simple editor (`Edit` pill / click a line); click `Save` to write to disk |
| `p` | Global (`.md` files) | Toggle rendered Markdown preview (`Preview` pill) |
| `g` | Global (Git repo) | Toggle Pane `[3]` between `Changes` and `History` |
| `Space` | Changes | Stage / unstage selected file |
| `a` / `u` | Changes | Stage all / unstage all |
| `c` | Global (Git repo) | Focus commit message box |
| `Ctrl+Enter` | Commit box | Commit staged (or stage all & commit) |
| `Esc` | Editor / Commit box / Peek / History | Discard/leave editor, exit commit input, close inline hunk peek, or return to the commit list |
| `r` | Global | Refresh file tree and Git status |
| `q` / `Ctrl+c` | Global (non-input) | Quit |

### Out of Scope (V1)
- In-TUI file editing, branch switching/merging, `git push`/`pull`, stash management, fuzzy file finder, or custom config files.

---

## 3. Tech Stack & Setup

- **Language:** Rust **1.90+** (required by OpenTUI + Tree-sitter syntax highlighting; 1.88+ minimum without Tree-sitter).
- **TUI Framework:** [OpenTUI Rust bindings](https://opentui.com/docs/bindings/rust/) (`anomalyco/opentui`, pinned release tag).
  - Layout: Yoga flexbox (`View` containers with `FlexDirection::Row` / `Column`, percentage widths, rounded borders).
  - Widgets: `ScrollBox`, `Text`, `Code` / `LineNumbers`, `Diff`, `Textarea` (for commit message).
  - Native Zig archive downloaded via `scripts/fetch-opentui.sh` into `vendor/opentui-native` (git-ignored) and wired in `.cargo/config.toml`:
    ```toml
    [env]
    OPENTUI_LIB_DIR = { value = "vendor/opentui-native", relative = true }
    OPENTUI_LIB_HINT = "run scripts/fetch-opentui.sh"
    ```
- **Git Integration:** `std::process::Command` calling system `git`:
  - Repo & branch: `git rev-parse --show-toplevel`, `git branch --show-current`
  - Status: `git status --porcelain=v1`
  - Per-file stats: `git diff --numstat` + `git diff --cached --numstat`
  - Diffs: `git diff --unified=3 -- <file>`, `git diff --cached --unified=3 -- <file>`, `git show HEAD:<file>` (for full-context split diff)
  - Stage / unstage: `git add -- <file>`, `git restore --staged -- <file>`, `git add -A`, `git reset`
  - Commit & latest log: `git commit -m <msg>`, `git log -1 --format="%h %s"`
- **Diff Computation (for Split Diff + Word Highlights):** `similar` crate (pure Rust, tiny, fast Myers diff for side-by-side alignment and inline word-level change spans).
- **CLI Args:** Minimal `std::env::args` (`glade [PATH]`, `-h`/`--help`, `-V`/`--version`).

---

## 4. Project Structure

```text
glade/
├── .cargo/
│   └── config.toml          # OPENTUI_LIB_DIR = vendor/opentui-native
├── scripts/
│   └── fetch-opentui.sh     # Downloads matching opentui-native archive (macOS/Linux)
├── vendor/                  # Git-ignored OpenTUI native library
├── Cargo.toml
├── PLAN.md
├── prototype.html           # Interactive browser TUI reference
└── src/
    ├── main.rs              # CLI args, path canonicalization, OpenTUI App bootstrap
    ├── theme.rs             # Tokyo Night color constants & Boxed border styles
    ├── app.rs               # Central AppState (focus, viewer mode, selection, refresh, toast)
    ├── fs_tree.rs           # Lazy directory tree (expand/collapse, flattened rows, git badges)
    ├── git.rs               # Git CLI wrapper (status, numstat, diffs, stage/unstage, commit, log)
    ├── diff_model.rs        # Side-by-side split diff + word-level spans + hunk map for File gutters
    └── ui/
        ├── mod.rs           # Root 3-pane Boxed layout + status bar + key/mouse routing
        ├── file_tree.rs     # Pane [1]: Files tree renderer
        ├── viewer.rs        # Pane [2]: File + gutter peek, VS Code Split Diff, Unified Diff
        └── git_changes.rs   # Pane [3]: Changes/History tabs + docked Commit box
```

---

## 5. Implementation Milestones

### Milestone 1 — Project & OpenTUI Bootstrap
- Initialize Cargo project (`cargo init`) and `.gitignore` (`target/`, `vendor/`).
- Add `scripts/fetch-opentui.sh` to fetch the matching `opentui-native` archive for macOS/Linux.
- Configure `Cargo.toml` (pinned `opentui` tag + `similar`) and `.cargo/config.toml`.
- Verify `glade .` launches cleanly in OpenTUI with Tokyo Night background and exits on `q` / `Ctrl+c`.

### Milestone 2 — Boxed 3-Pane Shell & Status Bar
- Implement `theme.rs` with Tokyo Night colors and rounded boxed pane borders.
- Build root layout (`20% | 59% | 21%`) + 1-row bottom status bar (`glade` badge, path, branch, key hints, toast slot).
- Wire focus switching (`Tab`, `Shift+Tab`, `1`/`2`/`3`, mouse click) with active border/title highlighting.

### Milestone 3 — Pane `[1]`: Lazy File Tree
- Implement `fs_tree.rs`: lazy directory reading, folders-first sorting, skipping `.git/`.
- Render tree rows with indentation, `▸`/`▾` glyphs, selection highlight, and Git status badges (`M`/`A`/`D`/`?`).
- Wire `j`/`k`/`↑`/`↓`, `Enter`, `h`/`l`/`←`/`→`, and mouse clicks.

### Milestone 4 — Git Status & Pane `[3]` List
- Implement `git.rs` repo detection, branch name, latest commit (`git log -1`), `git status --porcelain=v1`, and `--numstat`.
- Render `STAGED` / `UNSTAGED` / `UNTRACKED` groups with `+N -M` stats in Pane `[3]`.
- Handle non-Git directories cleanly (`"Not a git repository"` empty state).

### Milestone 5 — Pane `[2]`: File View + VS Code Split & Unified Diff
- Implement `diff_model.rs` using `similar` to align `HEAD` vs Working Tree lines, compute word-level change spans, and map changed line numbers to hunks.
- Render the header mode switcher (`[ File | Split | Unified ]`, `d` shortcut):
  - **Split Diff:** 2-column side-by-side with red/green gutters, word highlights, and spacer rows.
  - **Unified Diff:** single-column diff with `@@` hunks.
  - **File View:** syntax-highlighted lines with line numbers, VS Code gutter bars (`┃`), and inline hunk peek on `Enter`.
- Add binary-file detection and 2 MB preview cap.

### Milestone 6 — Stage, Unstage & Commit Flow
- Wire `Space` / `+`/`−` to stage/unstage individual files and `a`/`u` (`+ all`/`− all`) for bulk staging.
- Add the docked **Commit box** at the bottom of Pane `[3]` using OpenTUI `Textarea` + dynamic button (`✓ Commit (N staged)` / `✓ Stage all & Commit (N)`) + latest commit line.
- Wire `c` (focus), `Esc` (blur), and `Ctrl+Enter` / button click to execute `git commit`, refresh all 3 panes, update latest commit hash/message, and show status toast (or git error if commit fails).

### Milestone 7 — Polish & Local Install
- Wire `r` refresh preserving scroll/cursor positions where possible.
- Test edge cases: clean repo, staged + unstaged + untracked mix, deleted files, empty commit message, failed commit (e.g. pre-commit hook), non-Git directory, binary/large files, narrow terminal resize (`100×28`).
- Run `cargo install --path .` and verify `glade .` works globally from any directory.

### Milestone 8 — History Tab
- Add `git.rs` commit readers: `CommitSummary`, `CommitFile`, `CommitDetail`, `history(limit)`, `commit_detail(hash)`, and `show_blob(rev, path)`.
- Add the `Changes (N) | History` tab bar to Pane `[3]` (`g` toggles), with a newest-first commit list and a commit detail view (`N files changed`, changed-file rows).
- Open a commit's changed file as a parent-vs-commit diff in Pane `[2]`; pin the viewer so the 5s auto-refresh cannot replace it.
- Reload History on external commits (`auto_refresh`) while preserving the selected commit by hash; keep tabs/labels readable on narrow terminals (`100×28`).
