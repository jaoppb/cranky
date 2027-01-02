//! The command line: the global options and the command to run, parsed with clap.
//!
//! Clap's derive macros expand into `#[allow]` attributes, which `forbid` turns into hard
//! errors, so the parser is built with clap's builder API. Clap types stay in this module; the
//! rest of the app sees plain paths and names through [`AppEnvironment`].

pub(in crate::app) use aside::{FAILED, Reader, VALID, line};
pub(in crate::app) use bar::BAR_DEPRECATION;
use bar::{BAR, SURFACE, bar_group, surface_command, surface_group};
pub(in crate::app) use check::Report;
use clap::builder::{OsStringValueParser, TypedValueParser};
use clap::error::ErrorKind;
use clap::parser::ValueSource;
use clap::{Arg, ArgAction, ArgMatches, Command as ClapCommand};
use cranky_control::domain::ControlCommand;
use cranky_env::domain::{AppEnvironment, AssetsDir, AssetsDirError, InstanceName};
use cranky_events::state::notification_command::NotificationCommand;
pub(in crate::app) use eject::Eject;
pub(in crate::app) use eject::EjectError;
use eject::{
    config_command, image_command, lib_command, module_command, parse_config, parse_image,
    parse_lib, parse_module, parse_style, style_command,
};
use events::{events_command, parse_events};
pub(in crate::app) use inspect::Format;
pub(in crate::app) use inspect::Inspect;
use inspect::{Origin, PathOrigins};
pub(in crate::app) use instances::render as render_instances;
pub(in crate::app) use migrate::{Migrate, MigrateError, Outcome};
use migrate::{migrate_command, parse_migrate};
pub(in crate::app) use notifications::render as render_notifications;
use notifications::{NOTIFICATIONS, notifications_group, parse_notifications};
pub(in crate::app) use stats::render as render_stats;
use std::ffi::OsString;
use std::path::PathBuf;
pub(in crate::app) use store::StoreCommand;
use store::{STORE, parse_store, store_group};
pub(in crate::app) use store::{render_cleared, render_files as render_saved_files};
use thiserror::Error;

mod aside;
mod bar;
mod check;
mod eject;
mod events;
mod inspect;
mod instances;
mod migrate;
mod notifications;
mod stats;
mod store;

const ASSETS_DIR: &str = "assets-dir";
const CONFIG: &str = "config";
const INSTANCE: &str = "instance";
const RUN: &str = "run";
const MODULE: &str = "module";
const STYLE: &str = "style";
const LIB: &str = "lib";
const IMAGE: &str = "image";
const RELOAD: &str = "reload";
const EJECT: &str = "eject";
const EVENTS: &str = "events";
const NAME: &str = "name";
const CONFIG_GROUP: &str = "config";
const LIST: &str = "list";
const INSTANCES: &str = "instances";
const STATS: &str = "stats";
const PATHS: &str = "paths";
const CHECK: &str = "check";
const JSON: &str = "json";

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Command {
    /// Starts the bar; what `cranky` does without a command.
    Run,
    /// Sends a command to the running bar of the instance, over its control socket.
    Control(ControlCommand),
    /// Subscribes to the topics on the running bar and prints its events until interrupted.
    Events(Vec<String>),
    /// Asks the running bar for its module instances and prints them.
    Instances(Format),
    /// Asks the running bar for the counters of the modules called by the name, or of every
    /// module, and prints them.
    Stats(Option<String>, Format),
    /// Asks the notification service of the running bar, and prints what it answers.
    Notifications(NotificationCommand, Format),
    /// Lists or clears the saved data; needs no running bar.
    Store(StoreCommand),
    /// Prints what the bar would load and exits; needs no Wayland session.
    Inspect(Inspect),
    /// Copies builtins into the config directory; needs no Wayland session.
    Eject(Eject),
    /// Validates the config, its modules and their style sheets and exits; needs no Wayland
    /// session, and reads the connected outputs when there is one.
    Check(Format),
    /// Rewrites `[root]` of the config file as `[bar.main]`; needs no Wayland session.
    Migrate(Migrate),
}

/// The parsed command line.
#[derive(Debug)]
pub(super) struct Cli {
    config: Option<PathBuf>,
    assets_dir: Option<PathBuf>,
    instance: Option<InstanceName>,
    config_origin: Origin,
    assets_origin: Origin,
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
        .subcommand(module_group())
        .subcommand(surface_group())
        .subcommand(bar_group())
        .subcommand(notifications_group())
        .subcommand(store_group())
        .subcommand(events_command())
        .subcommand(style_group())
        .subcommand(lib_group())
        .subcommand(image_group())
        .subcommand(config_group())
}

/// `module`: reload for the running bar, the script list, the running instances, and eject.
fn module_group() -> ClapCommand {
    group(
        MODULE,
        "Commands for the modules",
        [
            reload_command_def("module", "modules"),
            json_command(
                LIST,
                "Lists every module script (the catalogue) and where it loads from",
            ),
            json_command(
                INSTANCES,
                "Lists the module instances the running bar has, as <bar>/<module>",
            ),
            stats_command(),
            module_command(),
        ],
    )
}

/// `style`: reload for the running bar, the style sheet list, and eject.
fn style_group() -> ClapCommand {
    group(
        STYLE,
        "Commands for the style sheets",
        [
            reload_command_def("style sheet", "style sheets"),
            json_command(LIST, "Lists every style sheet and where it loads from"),
            style_command(),
        ],
    )
}

/// `lib`: the script library list and eject.
fn lib_group() -> ClapCommand {
    group(
        LIB,
        "Commands for the script libraries that modules require or import",
        [
            json_command(LIST, "Lists every library and where it loads from"),
            lib_command(),
        ],
    )
}

/// `image`: the list of the images `embedded:` names, and eject.
fn image_group() -> ClapCommand {
    group(
        IMAGE,
        "Commands for the images that ui.image names embedded:<name>",
        [
            json_command(LIST, "Lists every image and where it loads from"),
            image_command(),
        ],
    )
}

/// `config`: the resolved paths, check, and eject.
fn config_group() -> ClapCommand {
    let about =
        "Prints the config file, config directory and assets directory, and what picked each";
    group(
        CONFIG_GROUP,
        "Inspects the configuration",
        [
            json_command(PATHS, about),
            json_command(
                CHECK,
                "Validates the config, the modules it names and their style sheets, and lists every problem",
            ),
            config_command(),
            migrate_command(),
        ],
    )
}

/// The `reload [<name>]` command of the `module` or `style` group: a command for the running
/// bar, sent over its control socket.
fn reload_command_def(one: &'static str, every: &'static str) -> ClapCommand {
    ClapCommand::new(RELOAD)
        .about(format!(
            "Reloads one {one}, or all {every} when none is named"
        ))
        .arg(
            Arg::new(NAME)
                .value_name("NAME")
                .help(format!("The {one} to reload; default: all {every}")),
        )
}

/// A command group such as `module`, which needs one of its commands.
fn group<const COUNT: usize>(
    name: &'static str,
    about: &'static str,
    commands: [ClapCommand; COUNT],
) -> ClapCommand {
    ClapCommand::new(name)
        .about(about)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommands(commands)
}

/// `module stats [<name>] [--json]`: a query of the running bar, sent over its control socket.
fn stats_command() -> ClapCommand {
    json_command(
        STATS,
        "Lists the render counters of the modules the running bar has run, slowest first",
    )
    .arg(
        Arg::new(NAME)
            .value_name("NAME")
            .help("The module to list, in every bar; default: every module"),
    )
}

/// The stats command a `module stats` line names.
fn stats_of(leaf: &ArgMatches) -> Result<Command, clap::Error> {
    let name = leaf.try_get_one::<String>(NAME).map_err(internal_error)?;
    Ok(Command::Stats(name.cloned(), format_of(leaf)))
}

/// A command that takes `--json`.
fn json_command(name: &'static str, about: &'static str) -> ClapCommand {
    ClapCommand::new(name).about(about).arg(
        Arg::new(JSON)
            .long(JSON)
            .action(ArgAction::SetTrue)
            .help("Print a JSON document for scripts instead of a table"),
    )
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
            "Read the builtin modules and styles from DIR, which must exist and is laid out \
             like the repository's assets/ (modules/, lib/, styles/ and images/), and watch it. A user override \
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
        .help("The name of this instance: letters, digits, '.', '_' and '-', but not '.' or '..'. Default: default")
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
            config_origin: origin_of(&matches, CONFIG),
            assets_origin: origin_of(&matches, ASSETS_DIR),
            command: command_of(&matches)?,
        })
    }

    /// The command to run: bare `cranky` is `cranky run`.
    pub(super) const fn command(&self) -> &Command {
        &self.command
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

    /// What to print for `inspect`, run against the environment `env` read at startup.
    ///
    /// # Errors
    ///
    /// Returns a [`CliError`] when a relative path cannot be made absolute.
    pub(super) fn inspect(
        &self,
        env: AppEnvironment,
        inspect: Inspect,
    ) -> Result<String, CliError> {
        inspect::render(self, env, inspect)
    }

    /// Like [`Self::apply`], but an `--assets-dir` that cannot be used is left out instead of
    /// being an error.
    fn apply_lenient(&self, env: AppEnvironment) -> Result<AppEnvironment, CliError> {
        let assets =
            given_path(self.assets_dir.as_ref())?.and_then(|path| AssetsDir::open(path).ok());
        self.apply_with(env, assets)
    }

    /// What to print for `eject`, once its files are written, against the environment `env`
    /// read at startup.
    ///
    /// # Errors
    ///
    /// Returns an [`EjectError`] when nothing could be written, or a file could not be.
    pub(super) fn eject(&self, env: AppEnvironment, eject: &Eject) -> Result<String, EjectError> {
        eject::run(self, env, eject)
    }

    /// What `check` found, run against the environment `env` read at startup.
    ///
    /// # Errors
    ///
    /// Returns a [`CliError`] when a path option cannot be resolved or is not usable.
    pub(super) fn check(&self, env: AppEnvironment) -> Result<Report, CliError> {
        check::run(self, env)
    }

    /// What `migrate` prints, and writes when asked to, against the environment `env` read at
    /// startup.
    ///
    /// # Errors
    ///
    /// Returns a [`MigrateError`] when the config cannot be read or migrated, or a write fails.
    pub(super) fn migrate(
        &self,
        env: AppEnvironment,
        migrate: Migrate,
    ) -> Result<Outcome, MigrateError> {
        migrate::run(self, env, migrate)
    }

    /// The rules that picked the config file and the assets directory.
    fn path_origins(&self) -> Result<PathOrigins, CliError> {
        let config = match self.config_file()? {
            Some(_) => self.config_origin,
            None => Origin::Default,
        };
        let assets = given_path(self.assets_dir.as_ref())?.map(|path| (path, self.assets_origin));
        Ok(PathOrigins::new(config, assets))
    }

    /// Applies the chosen config file, assets directory and instance on top of the environment
    /// read at startup.
    ///
    /// # Errors
    ///
    /// Returns a [`CliError`] when the config path cannot be resolved or the assets directory is
    /// not usable.
    pub(super) fn apply(&self, env: AppEnvironment) -> Result<AppEnvironment, CliError> {
        let assets = self.assets_dir()?;
        self.apply_with(env, assets)
    }

    /// Applies the chosen config file and instance, and `assets` as the assets directory.
    fn apply_with(
        &self,
        env: AppEnvironment,
        assets: Option<AssetsDir>,
    ) -> Result<AppEnvironment, CliError> {
        let env = match self.config_file()? {
            Some(path) => env.with_config_file(path),
            None => env,
        };
        let env = match assets {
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
    let Some((group, matches)) = matches.subcommand() else {
        return Ok(Command::Run);
    };
    match group {
        RUN => return Ok(Command::Run),
        EVENTS => return parse_events(matches),
        SURFACE | BAR => return parse_surface(group, matches),
        NOTIFICATIONS => return parse_notifications(matches),
        STORE => return parse_store(matches),
        _ => {}
    }
    let Some((verb, leaf)) = matches.subcommand() else {
        return Err(unknown_subcommand(group));
    };
    verb_of((group, verb), leaf)
}

/// The command `verb` of `group` names.
fn verb_of((group, verb): (&str, &str), leaf: &ArgMatches) -> Result<Command, clap::Error> {
    match (group, verb) {
        (MODULE, RELOAD) => reload_command(leaf, ControlCommand::ModuleReload),
        (STYLE, RELOAD) => reload_command(leaf, ControlCommand::StyleReload),
        (MODULE, INSTANCES) => Ok(Command::Instances(format_of(leaf))),
        (MODULE, STATS) => stats_of(leaf),
        (MODULE, EJECT) => Ok(Command::Eject(parse_module(leaf)?)),
        (STYLE, EJECT) => Ok(Command::Eject(parse_style(leaf)?)),
        (LIB, EJECT) => Ok(Command::Eject(parse_lib(leaf)?)),
        (IMAGE, EJECT) => Ok(Command::Eject(parse_image(leaf)?)),
        (CONFIG_GROUP, EJECT) => Ok(Command::Eject(parse_config(leaf))),
        (CONFIG_GROUP, CHECK) => Ok(Command::Check(format_of(leaf))),
        (CONFIG_GROUP, migrate::NAME) => Ok(Command::Migrate(parse_migrate(leaf))),
        _ => inspect_of(group, verb, leaf)
            .ok_or_else(|| unknown_subcommand(&format!("{group} {verb}"))),
    }
}

/// The clap error for a subcommand `name` that is declared in [`parser`] but not handled.
fn unknown_subcommand(name: &str) -> clap::Error {
    clap::Error::raw(ErrorKind::InvalidSubcommand, name.to_owned())
}

/// The command a `surface` line, or its deprecated `bar` spelling, names.
fn parse_surface(noun: &str, matches: &ArgMatches) -> Result<Command, clap::Error> {
    let (verb, leaf) = matches
        .subcommand()
        .ok_or_else(|| unknown_subcommand(noun))?;
    let command = surface_command(noun, verb, leaf)
        .ok_or_else(|| unknown_subcommand(&format!("{noun} {verb}")))?;
    command.map(Command::Control)
}

/// The `list` and `paths` command `verb` of `group` names, if it is one.
fn inspect_of(group: &str, verb: &str, leaf: &ArgMatches) -> Option<Command> {
    let format = format_of(leaf);
    let inspect = match (group, verb) {
        (MODULE, LIST) => Inspect::ModuleList(format),
        (STYLE, LIST) => Inspect::StyleList(format),
        (LIB, LIST) => Inspect::LibList(format),
        (IMAGE, LIST) => Inspect::ImageList(format),
        (CONFIG_GROUP, PATHS) => Inspect::ConfigPaths(format),
        _ => return None,
    };
    Some(Command::Inspect(inspect))
}

/// The output format a `list` or `paths` command asked for with `--json`.
fn format_of(leaf: &ArgMatches) -> Format {
    if leaf.get_flag(JSON) {
        Format::Json
    } else {
        Format::Text
    }
}

/// Where the value of option `id` came from: the flag or its variable; anything else, including
/// no value, is the default.
fn origin_of(matches: &ArgMatches, id: &str) -> Origin {
    match matches.value_source(id) {
        Some(ValueSource::CommandLine) => Origin::Flag,
        Some(ValueSource::EnvVariable) => Origin::Env,
        _ => Origin::Default,
    }
}

/// The reload command of a `module` or `style` group, built from the name `reload` names, if
/// any.
fn reload_command(
    reload: &ArgMatches,
    build: fn(Option<String>) -> ControlCommand,
) -> Result<Command, clap::Error> {
    let name = reload.try_get_one::<String>(NAME).map_err(internal_error)?;
    Ok(Command::Control(build(name.cloned())))
}

/// A mismatch between the arguments [`parser`] declares and the types read back, which is a
/// bug in this module, reported as a clap error (exit code 2) rather than a panic.
fn internal_error(error: clap::parser::MatchesError) -> clap::Error {
    clap::Error::raw(ErrorKind::Io, error)
}

#[cfg(test)]
mod tests;
