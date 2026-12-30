//! The terminal of the RUNOME desktop.

mod app;
mod colors;
mod keys;
mod preferences;
mod schemes;
mod search;
mod settings;
mod terminal;
mod view;

use std::{env, path::PathBuf, process::ExitCode};

use rtk::{
    Size,
    window::{WindowError, WindowOptions, run},
};
use tracing::error;
use tracing_subscriber::EnvFilter;

use crate::{app::Console, preferences::Preferences, terminal::Start};

pub const PREFERENCES_ARGUMENT: &str = "--preferences";
const USAGE: &str = "Usage: runome-console [--working-directory FOLDER] [-- COMMAND [ARGUMENT]...]\n       runome-console --preferences";

const TERMINAL_SIZE: Size = Size::new(780.0, 520.0);
const PREFERENCES_SIZE: Size = Size::new(640.0, 720.0);

/// Reads the command line, or returns what is wrong with it.
fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Start, String> {
    let mut arguments = arguments.into_iter();
    let mut start = Start::default();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--working-directory" => {
                let folder = arguments.next().ok_or("--working-directory needs a folder")?;
                start.folder = Some(PathBuf::from(folder));
            }
            "--" | "-e" => start.command = arguments.by_ref().collect(),
            _ => return Err(format!("unknown argument {argument}")),
        }
    }
    Ok(start)
}

fn main() -> ExitCode {
    let filter = EnvFilter::try_from_env("RUNOME_LOG").unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    let arguments: Vec<String> = env::args().skip(1).collect();
    if arguments == [PREFERENCES_ARGUMENT] {
        return finish(run(options(PREFERENCES_SIZE), Preferences::new));
    }
    let start = match parse(arguments) {
        Ok(start) => start,
        Err(problem) => {
            eprintln!("{problem}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    finish(run(options(TERMINAL_SIZE), |waker| Console::new(waker, start)))
}

fn options(size: Size) -> WindowOptions {
    WindowOptions {
        app_id: "org.runome.Console",
        size,
        min_size: Size::new(320.0, 200.0),
    }
}

fn finish(result: Result<(), WindowError>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(%error, "The console could not open");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_words(words: &str) -> Result<Start, String> {
        parse(words.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn everything_after_the_dashes_is_the_command() {
        let start = parse_words("--working-directory /tmp -- ls -l --all").expect("the arguments are valid");
        assert_eq!(start.command, ["ls", "-l", "--all"]);
        assert_eq!(start.folder, Some(PathBuf::from("/tmp")));
        assert_eq!(parse_words(""), Ok(Start::default()));
    }

    #[test]
    fn wrong_arguments_are_explained() {
        assert!(parse_words("--colour").is_err_and(|problem| problem.contains("--colour")));
        assert!(parse_words("--working-directory").is_err());
    }
}
