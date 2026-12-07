//! Command-line arguments.

use std::path::PathBuf;

/// What the process was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// No arguments: start the tray app (or do nothing if it already runs).
    Run,
    /// `--capture`: capture now, through the running instance if any.
    Capture,
    /// `--settings`: open the settings, without tray or hotkey.
    Settings,
    /// `--capture-to <file.png>`: capture the whole desktop to a file and exit
    /// (diagnostics).
    CaptureTo(PathBuf),
    /// `--translate`: the translation window for the text on standard
    /// input (empty when standard input is a terminal).
    Translate,
    /// `--translate-text <from|auto> <to>`: translate standard input and
    /// print the result, downloading the models if needed (diagnostics).
    TranslateText {
        /// Source language code, or `auto` to guess it.
        from: String,
        /// Target language code.
        to: String,
    },
    /// `--help`.
    Help,
}

/// Why the arguments could not be parsed. `Display` is English CLI output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CliError {
    /// An option that needs a value was the last argument.
    MissingValue(&'static str),
    /// An argument nobody understands.
    Unknown(String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingValue(opt) => write!(f, "{opt} needs a value"),
            Self::Unknown(arg) => write!(f, "unknown argument: {arg}"),
        }
    }
}

/// Usage text for `--help` and errors.
pub(crate) const USAGE: &str = "\
usage: cloudshot [--capture | --settings | --capture-to <file.png> | --translate |
                 --translate-text <from|auto> <to> | --help]
  (no option)       start CloudShot in the tray
  --capture         capture now (bind this to a desktop shortcut on Wayland)
  --settings        open the settings
  --capture-to F    save a capture of the whole desktop to F and exit
  --translate       open the translation window for the text on standard input
  --translate-text FROM TO
                    translate standard input (language codes such as es, en;
                    FROM may be auto) and print the result";

/// Parses the arguments after the program name.
pub(crate) fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Command, CliError> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Command::Run);
    };
    let command = match first.as_str() {
        "--capture" => Command::Capture,
        "--settings" => Command::Settings,
        "--translate" => Command::Translate,
        "--help" | "-h" => Command::Help,
        "--capture-to" => {
            let path = args.next().ok_or(CliError::MissingValue("--capture-to"))?;
            Command::CaptureTo(PathBuf::from(path))
        }
        "--translate-text" => {
            let missing = CliError::MissingValue("--translate-text");
            let from = args.next().ok_or(missing.clone())?;
            let to = args.next().ok_or(missing)?;
            Command::TranslateText { from, to }
        }
        _ => return Err(CliError::Unknown(first)),
    };
    match args.next() {
        Some(extra) => Err(CliError::Unknown(extra)),
        None => Ok(command),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn no_arguments_runs_the_app() {
        assert_eq!(parse(args(&[])), Ok(Command::Run));
    }

    #[test]
    fn flags() {
        assert_eq!(parse(args(&["--capture"])), Ok(Command::Capture));
        assert_eq!(parse(args(&["--settings"])), Ok(Command::Settings));
        assert_eq!(parse(args(&["--translate"])), Ok(Command::Translate));
        assert_eq!(parse(args(&["-h"])), Ok(Command::Help));
    }

    #[test]
    fn capture_to_takes_a_path() {
        assert_eq!(
            parse(args(&["--capture-to", "out.png"])),
            Ok(Command::CaptureTo(PathBuf::from("out.png")))
        );
        assert_eq!(
            parse(args(&["--capture-to"])),
            Err(CliError::MissingValue("--capture-to"))
        );
    }

    #[test]
    fn translate_text_takes_two_languages() {
        assert_eq!(
            parse(args(&["--translate-text", "auto", "en"])),
            Ok(Command::TranslateText {
                from: "auto".into(),
                to: "en".into()
            })
        );
        assert_eq!(
            parse(args(&["--translate-text", "es"])),
            Err(CliError::MissingValue("--translate-text"))
        );
    }

    #[test]
    fn unknown_and_extra_arguments_are_rejected() {
        assert_eq!(
            parse(args(&["--nope"])),
            Err(CliError::Unknown("--nope".into()))
        );
        assert_eq!(
            parse(args(&["--capture", "b"])),
            Err(CliError::Unknown("b".into()))
        );
    }
}
