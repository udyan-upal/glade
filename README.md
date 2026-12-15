# glade

[![CI](https://github.com/udyan-upal/glade/actions/workflows/ci.yml/badge.svg)](https://github.com/udyan-upal/glade/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-orange.svg)](https://www.rust-lang.org)

A fast, minimal terminal UI for browsing any directory or Git repository, viewing files and VS Code-style diffs, editing files with manual save, and staging/committing changes right from the terminal.

![glade terminal UI preview](assets/preview.png)

Built with **Rust** + [OpenTUI](https://opentui.com/docs/bindings/rust/) (`v0.9.17`), styled with **Boxed** rounded panes and a **Tokyo Night** palette.

```text
╭─ [1] Files ──── 11 items ─╮╭─ [2] src/main.rs  +6 -2 ── [File|Split|Unified] ─╮╭─ [3] Changes | History ─────╮
│ ▾ src/                    ││ src/main.rs (HEAD)      │ src/main.rs (Working)  ││ STAGED                  −all│
│   ▾ ui/                   ││ 14 │                    │ 14 │                   ││ A src/git.rs          +17  −│
│     mod.rs                ││ ░░ │ ░░░░░░░░░░░░░░░░░  │ 15 + let root = ...    ││ UNSTAGED                +all│
│     viewer.rs             ││ 15 - let state = new()  │ 16 + let state = load()││ M src/main.rs      +6 -2  +│
│   app.rs                  ││ 16 │                    │ 17 │                   ││ M PLAN.md          +5 -1  +│
│   git.rs                A ││ 17 │ ui::mount(&app);   │ 18 │ ui::mount(&app);  ││ UNTRACKED               +all│
│ ▶ main.rs               M ││                         │                        ││ ? notes.txt            +5  +│
│ Cargo.toml                ││                         │                        │├─────────────────────────────┤
│ PLAN.md                 M ││                         │                        ││ Commit message...           │
│ notes.txt               ? ││                         │                        ││ [  ✓ Commit (1 staged)   ]  │
│                           ││                         │                        ││ ● 002e9f0 feat: add quiet.. │
╰───────────────────────────╯╰──────────────────────────────────────────────────╯╰─────────────────────────────╯
 glade  ~/path/to/repo  main          Tab pane  j/k move  d view  Space stage  c commit  g changes/history  r refresh  q quit
```

## Features

- **`[1]` Files:** Lazy-loaded directory tree (dirs first, `.git/` skipped) with live Git status badges (`M`, `A`, `D`, `R`, `?`). Selecting a clean file opens `File` view; selecting a changed file opens its diff automatically.
- **`[2]` Viewer (`File` · `Split` · `Unified`):**
  - **Split Diff:** VS Code-style side-by-side view (`HEAD` vs Working Tree) with aligned lines, red/green gutters, spacer cells, and inline word-level highlights.
  - **Unified Diff:** Compact inline diff with `@@` hunk headers and old/new line numbers. This is the default view when you open a modified file (press `d` to cycle).
  - **File View:** Tree-sitter syntax highlighting, line numbers, VS Code-style colored git gutter bars, and `Enter` inline hunk peeks. Clicking any line — changed or clean — enters the editor.
  - **Simple Editor:** click the `Edit` pill, press `e`, or click a line in File view to edit the file in place with syntax highlighting. `Tab` inserts 4 spaces and `Enter` keeps the current line's indentation. Changes are kept in memory until you click the **`Save`** button — there is no auto-save. Press `Esc` to leave edit mode without saving (discarding any draft) and return to the previous non-edit view; unsaved changes block switching files or modes until saved or discarded with `Esc`.
  - **Markdown Preview:** `.md` files show a `Preview` pill in the viewer header; click it or press `p` to render headings, lists, task boxes, tables, links, and syntax-highlighted fenced code. Click again to return to the previous view.
  - Safe guardrails for binary files and files larger than 2 MiB.
- **`[3]` Changes, History & Commit:**
  - Tab bar `Changes (N) | History`; press `g` (or click a tab) to switch between the working tree and commit log.
  - **History:** Newest-first commit list with short hash, subject, and relative date. Click a commit (or press `Enter`) to see its `N files changed`, then click a file to open the **parent-vs-commit** diff in Pane `[2]`. The commit diff is pinned so the 5-second auto-refresh never replaces it; `Esc`/`h` returns to the commit list.
  - **Changes:** `Uncommitted` scope dropdown (Uncommitted / Staged / Unstaged), a status filter (`All`, `Modified`, `Added`, `Deleted`, `Untracked`), `View Diff +N -M` for the whole working tree, and a `Stage All` split menu.
  - Rows are grouped into collapsible **Staged** / **Tracked** / **Untracked** sections with counts, colored square status icons (`⊟` modified, `⊞` added/untracked, `⊠` deleted), per-file `+` / `−` staging buttons, and `+N -M` stats. Clicking `+` moves a file into the **Staged** section; `−` unstages it, and the `Staged` section collapses with its header chevron (or use the `Uncommitted` scope dropdown → `Staged` to filter to staged files only).
  - Stage/unstage single files (`Space` or the row `+`/`−` button, or the section `+`/`−` button) or all files (`a`/`u` or the `Stage All` menu).
  - **Branch bar:** `⎇ branch` and an `↑ N Push` split button (offers `Publish branch` when no upstream is configured).
  - Docked commit box (`c` to focus, `Ctrl+Enter` or click to commit) with an expand toggle, a `Commit Tracked` / `Commit All` split menu (tracked-only by default, so untracked files are not swept in), and a latest-commit `Copy` button for the short hash.
  - Works smoothly on plain non-Git directories (shows `"Not a git repository"` and hides the commit box).
- **Auto-Refresh:** Quietly checks for file and Git changes every **5 seconds** without resetting scroll positions or interrupting a commit draft. On the History tab, new commits appear automatically while the current selection is kept by hash.

## Resource Usage

`glade` is a single statically-linked TUI binary — no daemon, no webview.

Measured idle with `glade .` at the repo root (macOS 27.2.1, arm64, 16 GB RAM):

| Metric | Value |
| --- | --- |
| Physical footprint | **~5.4 MB** |
| RSS (footprint + shared pages) | **~9–10 MB** |
| CPU | 0% while idle, single thread |
| On-disk binary | 14 MB (OpenTUI linked statically) |

Reproduce on your own machine:

```sh
pid=$(pgrep -x glade)
ps -o rss= -p "$pid"          # RSS in KB
vmmap --summary "$pid"        # look for "Physical footprint"
```

Values vary a little with repository size and platform. Note that macOS shows an
enormous virtual size (~466 GB) for the process; nearly all of it is a single
guard-region reservation and consumes no physical RAM.

## Installation

### Prerequisites
- Rust **1.90+** (`rustc` / `cargo`)
- `git` on your `PATH` (optional — needed for Git panes)
- macOS (`arm64` / `x64`) or Linux (`x64` / `arm64`)

### Build & Install

```sh
git clone https://github.com/udyan-upal/glade.git
cd glade

# 1. Fetch OpenTUI v0.9.17 native static library into vendor/opentui-native
./scripts/fetch-opentui.sh

# 2. Build and install the `glade` binary into ~/.cargo/bin
cargo install --path .
```

The installed binary links OpenTUI statically (`libopentui.a`), so `glade` runs standalone from any directory.

## Usage

```sh
glade .                 # open current directory
glade /path/to/repo     # open a specific directory or repository
glade .mcp.json         # open a file along with its parent directory
glade                   # defaults to '.'
glade --help            # print usage
glade --version         # print version
```

## Keybindings

| Key | Scope | Action |
| --- | --- | --- |
| `Tab` / `Shift+Tab` or `1` `2` `3` | Global | Switch active pane |
| `j` / `k` or `↓` / `↑` | Active pane | Move selection (Files / Changes / History) or scroll (Viewer) |
| `Ctrl+d` / `Ctrl+u` or `PgDn` / `PgUp` | Active pane | Half-page / page scroll |
| `Enter` | Files / Changes / History / Viewer | Toggle folder, open file/diff, open commit or commit file, or toggle hunk peek in File view |
| `h` / `l` or `←` / `→` | Files / History | Collapse / expand folder, or leave a commit detail |
| `d` | Global | Cycle Viewer mode (`Split` → `Unified` → `File`) |
| `e` | Viewer (text files) | Enter the simple editor (same as clicking the `Edit` pill or a line in File view); click `Save` to write |
| `p` | Global (`.md` files) | Toggle rendered Markdown preview (same as clicking the `Preview` pill) |
| `g` | Global (Git repo) | Toggle Pane `[3]` between `Changes` and `History` (focuses Pane `[3]`) |
| `Space` | Changes | Stage / unstage selected file |
| `a` / `u` | Changes | Stage all / unstage all |
| `c` | Global (Git repo) | Focus commit message box |
| `Ctrl+Enter` | Commit box | Commit staged changes (or stage all & commit) |
| `Esc` | Editor / Commit box / Peek / History | Discard/leave editor, exit commit input, close inline hunk peek, or return from a commit detail to the commit list |
| `r` | Global | Force immediate refresh |
| `q` / `Ctrl+c` | Global (non-input) | Quit |

Mouse clicks are also supported across all three panes (selecting rows, switching `Changes`/`History` tabs, opening commits and commit files, clicking tree Git badges, switching `File`/`Split`/`Unified`, clicking a line to edit, staging/unstaging, and committing).

## Development

```sh
./scripts/fetch-opentui.sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- .
```

The interactive browser reference lives in [`prototype.html`](prototype.html).

## Contributing

Contributions are very welcome! Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) before opening an issue or pull request.

- Report bugs and request features using the GitHub issue templates.
- Follow the [Code of Conduct](CODE_OF_CONDUCT.md).
- Report security vulnerabilities privately as described in [`SECURITY.md`](SECURITY.md).
- By contributing, you agree that your contributions will be licensed under the MIT License.

## License

This project is licensed under the [MIT License](LICENSE).
