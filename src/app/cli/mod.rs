//! The command line: the global options and the command to run, parsed with clap.
//!
//! Clap's derive macros expand into `#[allow]` attributes, which `forbid` turns into hard
//! errors, so the parser is built with clap's builder API. Clap types stay in this module; the
//! rest of the app sees plain paths and names through [`AppEnvironment`].

use crate::shared::env::domain::{AppEnvironment, AssetsDir, AssetsDirError, InstanceName};
use clap::builder::{OsStringValueParser, TypedValueParser};
use clap::error::ErrorKind;
use clap::{Arg, ArgMatches, Command as ClapCommand};
use std::ffi::OsString;
use std::path::PathBuf;
use thiserror::Error;

const ASSETS_DIR: &str = "assets-dir";
const CONFIG: &str = "config";
const INSTANCE: &str = "instance";
const RUN: &str = "run";

/// Why the parsed options could not be turned into an environment.
#[derive(Error, Debug)]
pub enum CliError {
    /// A relative `--config` path cannot be made absolute without the current directory.
    #[error("Cannot resolve the --config path against the working directory: {0}")]
    WorkingDirectory(std::io::Error),
    /// `--assets-dir` names something that is not an existing directory.
    #[error(transparent)]
    AssetsDir(#[from] AssetsDirError),
}

/// What cranky does; bare `cranky` is [`Command::Run`].
///
/// Later commands are new variants and new clap subcommands in [`parser`]: each of them sees the
/// global options of [`Cli`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    /// Starts the bar; what `cranky` does without a command.
    Run,
}

/// The parsed command line.
#[derive(Debug)]
pub(super) struct Cli {
    config: Option<PathBuf>,
    assets_dir: Option<PathBuf>,
    instance: Option<InstanceName>,
    command: Command,
}

/// The clap parser: the global options, valid on every command before or after it.
fn parser() -> ClapCommand {
    ClapCommand::new("cranky")
        .version(env!("CARGO_PKG_VERSION"))
        .about("A minimalist, performant, and modular bar for Hyprland")
        .long_about(
            "A minimalist, performant, and modular bar for Hyprland.\n\n\
             Without a command, cranky runs the bar. The global options are valid on every \
             command, before or after it.",
        )
        .arg(config_arg())
        .arg(assets_dir_arg())
        .arg(instance_arg())
        .subcommand(ClapCommand::new(RUN).about("Starts the bar; what `cranky` does by default"))
}

/// `--config` and `CRANKY_CONFIG`; an empty value reaches [`Cli::config_file`], which counts it
/// as not given.
fn config_arg() -> Arg {
    Arg::new(CONFIG)
        .long(CONFIG)
        .env("CRANKY_CONFIG")
        .value_name("PATH")
        .global(true)
        .value_parser(OsStringValueParser::new().map(PathBuf::from))
        .help(
            "The configuration file; it must exist. Default: config.toml in the config \
             directory ($XDG_CONFIG_HOME/cranky, or ~/.config/cranky)",
        )
}

/// `--assets-dir` and `CRANKY_ASSETS_DIR`; an empty value counts as not given, like `--config`.
fn assets_dir_arg() -> Arg {
    Arg::new(ASSETS_DIR)
        .long(ASSETS_DIR)
        .env("CRANKY_ASSETS_DIR")
        .value_name("DIR")
        .global(true)
        .value_parser(OsStringValueParser::new().map(PathBuf::from))
        .help(
            "Read the builtin widgets and styles from DIR, which must exist and is laid out \
             like the repository's assets/ (widgets/ and styles/), and watch it. A user override \
             still wins and a file missing from DIR comes from the binary. Default: unset, \
             everything comes from the binary",
        )
}

/// `--instance` and `CRANKY_INSTANCE`; a name outside `[A-Za-z0-9._-]` is a usage error.
fn instance_arg() -> Arg {
    Arg::new(INSTANCE)
        .long(INSTANCE)
        .env("CRANKY_INSTANCE")
        .value_name("NAME")
        .global(true)
        .value_parser(parse_instance)
        .help("The name of this instance: letters, digits, '.', '_' and '-'. Default: $WAYLAND_DISPLAY")
}

/// Checks an instance name, which makes a bad one a usage error.
fn parse_instance(name: &str) -> Result<InstanceName, String> {
    InstanceName::parse(name).map_err(|error| error.to_string())
}

impl Cli {
    /// Parses the process arguments and environment; `--help`, `--version` and a usage error
    /// print their message and end the process, with exit code 2 for the error.
    pub(super) fn from_process() -> Self {
        Self::try_parse_from(std::env::args_os()).unwrap_or_else(|error| error.exit())
    }

    /// Parses `args`, the program name first, and the `CRANKY_*` variables.
    ///
    /// # Errors
    ///
    /// Returns clap's error for `--help`, `--version` and a usage error.
    pub(super) fn try_parse_from<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let matches = parser().try_get_matches_from(args)?;
        let config = matches
            .try_get_one::<PathBuf>(CONFIG)
            .map_err(internal_error)?;
        let assets_dir = matches
            .try_get_one::<PathBuf>(ASSETS_DIR)
            .map_err(internal_error)?;
        let instance = matches
            .try_get_one::<InstanceName>(INSTANCE)
            .map_err(internal_error)?;
        Ok(Self {
            config: config.cloned(),
            assets_dir: assets_dir.cloned(),
            instance: instance.cloned(),
            command: command_of(&matches)?,
        })
    }

    /// The command to run: bare `cranky` is `cranky run`.
    pub(super) const fn command(&self) -> Command {
        self.command
    }

    /// The `--config` path, absolute; an empty one counts as not given, so the XDG location
    /// applies.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::WorkingDirectory`] when the current directory is needed to make a
    /// relative path absolute and cannot be read.
    pub(super) fn config_file(&self) -> Result<Option<PathBuf>, CliError> {
        given_path(self.config.as_ref())
    }

    /// The `--assets-dir` directory, absolute, checked to exist; an empty value counts as not
    /// given, so everything comes from the binary.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::WorkingDirectory`] when a relative path cannot be made absolute and
    /// [`CliError::AssetsDir`] when the path is not an existing directory.
    pub(super) fn assets_dir(&self) -> Result<Option<AssetsDir>, CliError> {
        let Some(path) = given_path(self.assets_dir.as_ref())? else {
            return Ok(None);
        };
        Ok(Some(AssetsDir::open(path)?))
    }

    /// Applies the chosen config file, assets directory and instance on top of the environment
    /// read at startup.
    ///
    /// # Errors
    ///
    /// Returns a [`CliError`] when the config path cannot be resolved or the assets directory is
    /// not usable.
    pub(super) fn apply(&self, env: AppEnvironment) -> Result<AppEnvironment, CliError> {
        let env = match self.config_file()? {
            Some(path) => env.with_config_file(path),
            None => env,
        };
        let env = match self.assets_dir()? {
            Some(dir) => env.with_assets_dir(dir),
            None => env,
        };
        Ok(match &self.instance {
            Some(instance) => env.with_instance(instance.clone()),
            None => env,
        })
    }
}

/// A path option as an absolute path; none when it was not given or is empty.
fn given_path(path: Option<&PathBuf>) -> Result<Option<PathBuf>, CliError> {
    let Some(path) = path.filter(|path| !path.as_os_str().is_empty()) else {
        return Ok(None);
    };
    std::path::absolute(path)
        .map(Some)
        .map_err(CliError::WorkingDirectory)
}

/// The command a parsed command line names; none means `run`.
///
/// A subcommand declared in [`parser`] but missing here is reported, never run as `run`.
fn command_of(matches: &ArgMatches) -> Result<Command, clap::Error> {
    match matches.subcommand_name() {
        None | Some(RUN) => Ok(Command::Run),
        Some(other) => Err(clap::Error::raw(ErrorKind::InvalidSubcommand, other)),
    }
}

/// A mismatch between the arguments [`parser`] declares and the types read back, which is a
/// bug in this module, reported as a clap error (exit code 2) rather than a panic.
fn internal_error(error: clap::parser::MatchesError) -> clap::Error {
    clap::Error::raw(ErrorKind::Io, error)
}

#[cfg(test)]
mod tests;
