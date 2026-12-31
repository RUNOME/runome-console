//! The terminal of the RUNOME desktop.

mod app;
mod colors;
mod keys;
mod preferences;
mod profiles;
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

use crate::{app::Console, preferences::Preferences, profiles::Profiles, terminal::Start};

pub const PREFERENCES_ARGUMENT: &str = "--preferences";
pub const PROFILE_ARGUMENT: &str = "--profile";
const USAGE: &str = "Usage: runome-console [--profile NAME] [--working-directory FOLDER] [-- COMMAND [ARGUMENT]...]\n       runome-console --preferences [--profile NAME]";

const TERMINAL_SIZE: Size = Size::new(780.0, 520.0);
const PREFERENCES_SIZE: Size = Size::new(640.0, 720.0);

#[derive(Debug, Default, PartialEq, Eq)]
struct Arguments {
    start: Start,
    /// The name of a set of preferences, or nothing for the usual one.
    profile: Option<String>,
    is_preferences: bool,
    is_help: bool,
}

/// Reads the command line, or returns what is wrong with it.
fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Arguments, String> {
    let mut arguments = arguments.into_iter();
    let mut wanted = Arguments::default();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--working-directory" => {
                let folder = arguments.next().ok_or("--working-directory needs a folder")?;
                wanted.start.folder = Some(PathBuf::from(folder));
            }
            PROFILE_ARGUMENT => {
                wanted.profile = Some(arguments.next().ok_or("--profile needs a name")?);
            }
            PREFERENCES_ARGUMENT => wanted.is_preferences = true,
            "--help" => wanted.is_help = true,
            "--" | "-e" => wanted.start.command = arguments.by_ref().collect(),
            _ => return Err(format!("unknown argument {argument}")),
        }
    }
    Ok(wanted)
}

fn main() -> ExitCode {
    let filter = EnvFilter::try_from_env("RUNOME_LOG").unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    let arguments = match parse(env::args().skip(1)) {
        Ok(arguments) => arguments,
        Err(problem) => {
            eprintln!("{problem}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    if arguments.is_help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let (profiles, profile) = match choose_profile(arguments.profile) {
        Ok(chosen) => chosen,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };
    if arguments.is_preferences {
        return finish(run(options(PREFERENCES_SIZE), |waker| {
            Preferences::new(waker, profiles, profile)
        }));
    }
    finish(run(options(TERMINAL_SIZE), |waker| {
        Console::new(waker, arguments.start, profiles, profile)
    }))
}

/// Finds the profile with a name, or the usual one.
fn choose_profile(name: Option<String>) -> Result<(Profiles, String), String> {
    let problem = |error| format!("The profiles cannot be read: {error}");
    let profiles = Profiles::open().map_err(problem)?;
    let name = match name {
        Some(name) if !profiles.has(&name) => return Err(format!("There is no profile with the name {name}")),
        Some(name) => name,
        None => profiles.usual().map_err(problem)?,
    };
    Ok((profiles, name))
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

    fn parse_words(words: &str) -> Result<Arguments, String> {
        parse(words.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn everything_after_the_dashes_is_the_command() {
        let start =
            parse_words("--profile Work --working-directory /tmp -- ls -l --all").expect("the arguments are valid");
        let (start, profile) = (start.start, start.profile);
        assert_eq!(profile.as_deref(), Some("Work"));
        assert_eq!(start.command, ["ls", "-l", "--all"]);
        assert_eq!(start.folder, Some(PathBuf::from("/tmp")));
        assert_eq!(parse_words(""), Ok(Arguments::default()));
    }

    #[test]
    fn wrong_arguments_are_explained() {
        assert!(parse_words("--colour").is_err_and(|problem| problem.contains("--colour")));
        assert!(parse_words("--working-directory").is_err());
    }
}
