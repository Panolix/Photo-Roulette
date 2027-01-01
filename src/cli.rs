//! Command-line argument parsing and help output.

use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub enum CliAction {
    Run {
        initial_paths: Vec<PathBuf>,
        smoke_test: bool,
    },
    PrintHelp,
    PrintVersion,
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliAction, String> {
    let mut initial_paths = Vec::new();
    let mut smoke_test = false;
    let mut positional_only = false;

    for argument in args {
        if positional_only {
            initial_paths.push(PathBuf::from(argument));
            continue;
        }
        match argument.as_str() {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(CliAction::PrintHelp),
            "-V" | "--version" => return Ok(CliAction::PrintVersion),
            "--smoke-test" => smoke_test = true,
            value if value.starts_with('-') => {
                return Err(format!("Unknown option: {value}"));
            }
            value => initial_paths.push(PathBuf::from(value)),
        }
    }

    Ok(CliAction::Run {
        initial_paths,
        smoke_test,
    })
}

pub fn print_help() {
    println!(
        "Photo Roulette {version}\n\
         Deal photos and videos one at a time, with no repeats in a round.\n\n\
         USAGE:\n\
         \x20   photo-roulette [OPTIONS] [--] [FOLDER_OR_FILE ...]\n\n\
         OPTIONS:\n\
         \x20   -h, --help         Show this help\n\
         \x20   -V, --version      Show the version\n\
         \x20   --smoke-test       Open, verify startup, and exit (CI)\n\n\
         CONTROLS:\n\
         \x20   Space              Deal the next item (or step forward after going back)\n\
         \x20   Backspace          Go back to the previous item\n\
         \x20   Left / Right       Photos: previous / next; video: seek -/+ 5 seconds\n\
         \x20   Cmd+O / Ctrl+O     Open the folder picker\n\
         \x20   Click video / P    Pause / play (replays if ended)\n\
         \x20   Drag timeline      Seek\n\
         \x20   R                  Restart the current video\n\
         \x20   M                  Mute / unmute\n\
         \x20   F                  Toggle fullscreen\n\
         \x20   E                  Reveal the current file in your file manager\n\
         \x20   C                  Copy the current photo to the clipboard\n\
         \x20   X                  Exclude the current item for this session\n\
         \x20   Z                  Undo last skip (10s window)\n\
         \x20   ?                  Open / close the shortcuts cheat-sheet\n\
         \x20   Esc                Close a dialog or exit fullscreen\n\n\
         Video playback needs ffmpeg. Photos work without it.",
        version = env!("CARGO_PKG_VERSION")
    );
}

#[cfg(test)]
mod tests {
    use super::{CliAction, parse_args};
    use std::path::PathBuf;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn parses_multiple_paths_and_double_dash() {
        let action = parse_args(args(&["--smoke-test", "--", "-weird-folder", "extra"]))
            .expect("parse should succeed");
        assert_eq!(
            action,
            CliAction::Run {
                initial_paths: vec![PathBuf::from("-weird-folder"), PathBuf::from("extra")],
                smoke_test: true,
            }
        );
    }

    #[test]
    fn rejects_unknown_options() {
        assert!(parse_args(args(&["--nope"])).is_err());
    }

    #[test]
    fn handles_help_and_version() {
        assert_eq!(parse_args(args(&["--help"])), Ok(CliAction::PrintHelp));
        assert_eq!(parse_args(args(&["-V"])), Ok(CliAction::PrintVersion));
    }
}
