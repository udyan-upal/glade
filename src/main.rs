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

fn validate_and_canonicalize(path: &Path) -> std::result::Result<PathBuf, String> {
    if !path.exists() {
        return Err(format!("path does not exist: {}", path.display()));
    }
    if !path.is_dir() {
        return Err(format!("not a directory: {}", path.display()));
    }
    std::fs::canonicalize(path)
        .map_err(|err| format!("failed to resolve {}: {err}", path.display()))
}

fn print_help() {
    println!(
        "\
glade {version}
Fast terminal UI for browsing any directory or Git repository.

USAGE:
    glade [OPTIONS] [PATH]

ARGS:
    [PATH]    Directory to open (defaults to current directory '.')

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

    let root = match validate_and_canonicalize(&target) {
        Ok(root) => root,
        Err(msg) => {
            eprintln!("glade: {msg}");
            std::process::exit(1);
        }
    };

    let app = App::new(AppOptions::default())?;
    let state = AppState::load(root);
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
    fn validate_dir_rejects_missing_and_files() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("glade_main_test_{nanos}"));
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join("sample.txt");
        std::fs::write(&file, "hello").unwrap();

        assert!(validate_and_canonicalize(&base).is_ok());
        assert!(validate_and_canonicalize(&file).is_err());
        assert!(validate_and_canonicalize(&base.join("missing")).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}
