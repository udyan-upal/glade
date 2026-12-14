use glade::app::AppState;
use opentui::prelude::*;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
    Run(PathBuf),
}

fn parse_args<I>(args: I) -> std::result::Result<CliAction, String>
where
    I: IntoIterator<Item = String>,
{
    let mut path: Option<PathBuf> = None;
    let mut after_dash_dash = false;

    for arg in args.into_iter().skip(1) {
        if !after_dash_dash {
            match arg.as_str() {
                "-h" | "--help" => return Ok(CliAction::Help),
                "-V" | "--version" => return Ok(CliAction::Version),
                "--" => {
                    after_dash_dash = true;
                    continue;
                }
                s if s.starts_with('-') && s != "-" => {
                    return Err(format!(
                        "unknown option: {s}\nTry 'glade --help' for usage."
                    ));
                }
                _ => {}
            }
        }
        if path.is_some() {
            return Err(format!(
                "unexpected extra argument: {arg}\nTry 'glade --help' for usage."
            ));
        }
        path = Some(PathBuf::from(arg));
    }

    Ok(CliAction::Run(path.unwrap_or_else(|| PathBuf::from("."))))
}

#[derive(Debug, PartialEq, Eq)]
struct ResolvedTarget {
    root: PathBuf,
    initial_file: Option<PathBuf>,
}

fn resolve_target(path: &Path) -> std::result::Result<ResolvedTarget, String> {
    if !path.exists() {
        return Err(format!("path does not exist: {}", path.display()));
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|err| format!("failed to resolve {}: {err}", path.display()))?;
    if canonical.is_dir() {
        Ok(ResolvedTarget {
            root: canonical,
            initial_file: None,
        })
    } else if canonical.is_file() {
        let parent = canonical
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| format!("file has no parent directory: {}", path.display()))?;
        Ok(ResolvedTarget {
            root: parent,
            initial_file: Some(canonical),
        })
    } else {
        Err(format!("not a file or directory: {}", path.display()))
    }
}

fn print_help() {
    println!(
        "\
glade {version}
Fast terminal UI for browsing any directory or Git repository.

USAGE:
    glade [OPTIONS] [PATH]

ARGS:
    [PATH]    Directory or file to open (defaults to current directory '.')

OPTIONS:
    -h, --help       Print help information
    -V, --version    Print version information",
        version = env!("CARGO_PKG_VERSION")
    );
}

fn main() -> opentui::Result<()> {
    let action = match parse_args(std::env::args()) {
        Ok(action) => action,
        Err(msg) => {
            eprintln!("glade: {msg}");
            std::process::exit(2);
        }
    };

    let target = match action {
        CliAction::Help => {
            print_help();
            return Ok(());
        }
        CliAction::Version => {
            println!("glade {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        CliAction::Run(path) => path,
    };

    let resolved = match resolve_target(&target) {
        Ok(resolved) => resolved,
        Err(msg) => {
            eprintln!("glade: {msg}");
            std::process::exit(1);
        }
    };

    let app = App::new(AppOptions::default())?;
    let state = match resolved.initial_file {
        Some(file) => AppState::load_with_file(resolved.root, file),
        None => AppState::load(resolved.root),
    };
    glade::ui::mount(&app, state);
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn cli_parses_defaults_flags_and_paths() {
        assert_eq!(
            parse_args(args(&["glade"])),
            Ok(CliAction::Run(PathBuf::from(".")))
        );
        assert_eq!(
            parse_args(args(&["glade", "/tmp"])),
            Ok(CliAction::Run(PathBuf::from("/tmp")))
        );
        assert_eq!(parse_args(args(&["glade", "-h"])), Ok(CliAction::Help));
        assert_eq!(parse_args(args(&["glade", "--help"])), Ok(CliAction::Help));
        assert_eq!(parse_args(args(&["glade", "-V"])), Ok(CliAction::Version));
        assert_eq!(
            parse_args(args(&["glade", "--version"])),
            Ok(CliAction::Version)
        );
        assert_eq!(
            parse_args(args(&["glade", "--", "-weird-dir"])),
            Ok(CliAction::Run(PathBuf::from("-weird-dir")))
        );
        assert!(parse_args(args(&["glade", "--unknown"])).is_err());
        assert!(parse_args(args(&["glade", "a", "b"])).is_err());
    }

    #[test]
    fn resolve_target_handles_dirs_files_and_missing_paths() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("glade_main_test_{nanos}"));
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join("sample.txt");
        std::fs::write(&file, "hello").unwrap();

        let canon_base = std::fs::canonicalize(&base).unwrap();
        let canon_file = std::fs::canonicalize(&file).unwrap();

        assert_eq!(
            resolve_target(&base),
            Ok(ResolvedTarget {
                root: canon_base.clone(),
                initial_file: None,
            })
        );
        assert_eq!(
            resolve_target(&file),
            Ok(ResolvedTarget {
                root: canon_base,
                initial_file: Some(canon_file),
            })
        );
        assert!(resolve_target(&base.join("missing")).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}
