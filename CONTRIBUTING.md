# Contributing to glade

Thanks for your interest in improving glade! Contributions of all sizes are welcome — bug reports, documentation fixes, new features, and code reviews.

## Code of Conduct

By participating in this project, you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## Getting Started

### Prerequisites

- Rust **1.90+** (`rustc` and `cargo`)
- `git` on your `PATH` (optional for using the app, required for Git-related development)
- macOS (`arm64` / `x64`) or Linux (`arm64` / `x64`)
- `curl` and `unzip` to fetch the OpenTUI native library

### Local setup

```sh
git clone https://github.com/udyan-upal/glade.git
cd glade

# Fetch the pinned OpenTUI native library into vendor/opentui-native
./scripts/fetch-opentui.sh

# Run the app
cargo run -- .

# Run the checks
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The `prototype.html` file is an interactive browser preview of the UI and is a useful reference when changing visuals. You can open it directly in a browser.

## How to Contribute

### Reporting bugs

Open an issue using the **Bug report** template. Please include:

- Your OS, terminal, and Rust version
- Steps to reproduce the problem
- What you expected to happen and what actually happened
- A screenshot or terminal capture if applicable

### Suggesting features

Open an issue using the **Feature request** template. Describe the problem you want to solve and your proposed solution before opening a large pull request, so we can agree on the approach first.

### Submitting changes

1. Fork the repository and create a branch from `main`:
   ```sh
   git checkout -b fix/short-description
   ```
2. Keep changes focused and consistent with the existing code style.
3. Add or update tests for behavior changes.
4. Make sure the checks pass:
   ```sh
   cargo fmt --all -- --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```
5. Update `README.md` / `PLAN.md` if user-facing behavior or keybindings change.
6. Open a pull request using the PR template and describe what changed and how you tested it.

## Project Layout

| Path | Purpose |
| --- | --- |
| `src/main.rs` | CLI argument parsing and app bootstrap |
| `src/app.rs` | Central application state, staging, commits, history, editor logic |
| `src/git.rs` | Git CLI wrapper and diff/commit readers |
| `src/fs_tree.rs` | Lazy directory tree model |
| `src/diff_model.rs` | Split/unified diff computation and word-level spans |
| `src/highlight.rs` | Tokyo Night syntax highlighting |
| `src/theme.rs` | Palette and border styling |
| `src/ui/` | OpenTUI widgets: files, viewer/editor, changes/history |
| `tests/` | End-to-end UI flows and behavior tests |
| `prototype.html` | Interactive browser reference for the TUI |

## Guidelines

- Keep the UI responsive and terminal-friendly; test at both wide (`158×40`) and narrow (`100×28`) sizes.
- Prefer small, focused PRs over large unrelated changes.
- Do not auto-save files in the editor; saving must remain an explicit user action.
- Be respectful and constructive in issues and reviews.

## License

By contributing, you agree that your contributions will be licensed under the [MIT License](LICENSE).
