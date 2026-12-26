//! The clap definitions of the eject commands and how their matches become an [`Eject`].

use super::{Eject, Engine, Overwrite, Selection, Styles};
use crate::app::cli::{EJECT, NAME, internal_error};
use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgGroup, ArgMatches, Command as ClapCommand};

const ALL: &str = "all";
const FORCE: &str = "force";
const ENGINE: &str = "engine";
const WITH_STYLE: &str = "with-style";
const TARGET: &str = "target";

/// `module eject <name>... | --all [--engine lua|rhai] [--with-style] [--force]`.
pub(in crate::app::cli) fn module_command() -> ClapCommand {
    selecting("Copies builtin modules into the config directory", "module")
        .arg(engine_arg())
        .arg(flag(
            WITH_STYLE,
            "Also copy the style sheet of the same name",
        ))
}

/// `lib eject <name>... | --all [--engine lua|rhai] [--force]`.
pub(in crate::app::cli) fn lib_command() -> ClapCommand {
    selecting(
        "Copies builtin script libraries into the config directory",
        "library",
    )
    .arg(engine_arg())
}

/// `--engine lua|rhai`, Lua by default.
fn engine_arg() -> Arg {
    Arg::new(ENGINE)
        .long(ENGINE)
        .value_name("ENGINE")
        .value_parser(PossibleValuesParser::new(["lua", "rhai"]))
        .default_value("lua")
        .help("The script flavour to copy")
}

/// `style eject <name>... | --all [--force]`.
pub(in crate::app::cli) fn style_command() -> ClapCommand {
    selecting(
        "Copies builtin style sheets into the config directory",
        "style sheet",
    )
}

/// `image eject <name>... | --all [--force]`.
pub(in crate::app::cli) fn image_command() -> ClapCommand {
    selecting("Copies builtin images into the config directory", "image")
}

/// `config eject [--force]`.
pub(in crate::app::cli) fn config_command() -> ClapCommand {
    ClapCommand::new(EJECT)
        .about("Writes the default config.toml where the bar reads its configuration")
        .arg(force())
}

/// An `eject` command that takes names or `--all`, and `--force`.
fn selecting(about: &'static str, kind: &'static str) -> ClapCommand {
    ClapCommand::new(EJECT)
        .about(about)
        .arg(
            Arg::new(NAME)
                .value_name("NAME")
                .num_args(1..)
                .help(format!("The {} to copy", plural(kind))),
        )
        .arg(flag(ALL, format!("Copy every builtin {kind}")))
        .group(ArgGroup::new(TARGET).args([NAME, ALL]).required(true))
        .arg(force())
}

/// `kind` in the plural.
fn plural(kind: &str) -> String {
    kind.strip_suffix('y')
        .map_or_else(|| format!("{kind}s"), |stem| format!("{stem}ies"))
}

/// `--force`.
fn force() -> Arg {
    flag(FORCE, "Replace files that already exist")
}

/// A flag without a value.
fn flag(name: &'static str, help: impl Into<clap::builder::StyledStr>) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::SetTrue)
        .help(help)
}

/// The `module eject` command `leaf` names.
pub(in crate::app::cli) fn parse_module(leaf: &ArgMatches) -> Result<Eject, clap::Error> {
    Ok(Eject::Module {
        selection: selection(leaf)?,
        engine: engine(leaf)?,
        styles: if leaf.get_flag(WITH_STYLE) {
            Styles::Include
        } else {
            Styles::Skip
        },
        overwrite: overwrite(leaf),
    })
}

/// The `--engine` value: the parser only lets `lua` and `rhai` through.
fn engine(leaf: &ArgMatches) -> Result<Engine, clap::Error> {
    let engine = leaf.try_get_one::<String>(ENGINE).map_err(internal_error)?;
    match engine.map(String::as_str) {
        Some("lua") => Ok(Engine::Lua),
        Some("rhai") => Ok(Engine::Rhai),
        other => Err(clap::Error::raw(
            clap::error::ErrorKind::InvalidValue,
            format!("unsupported engine {other:?}"),
        )),
    }
}

/// The `style eject` command `leaf` names.
pub(in crate::app::cli) fn parse_style(leaf: &ArgMatches) -> Result<Eject, clap::Error> {
    Ok(Eject::Style {
        selection: selection(leaf)?,
        overwrite: overwrite(leaf),
    })
}

/// The `lib eject` command `leaf` names.
pub(in crate::app::cli) fn parse_lib(leaf: &ArgMatches) -> Result<Eject, clap::Error> {
    Ok(Eject::Lib {
        selection: selection(leaf)?,
        engine: engine(leaf)?,
        overwrite: overwrite(leaf),
    })
}

/// The `image eject` command `leaf` names.
pub(in crate::app::cli) fn parse_image(leaf: &ArgMatches) -> Result<Eject, clap::Error> {
    Ok(Eject::Image {
        selection: selection(leaf)?,
        overwrite: overwrite(leaf),
    })
}

/// The `config eject` command `leaf` names.
pub(in crate::app::cli) fn parse_config(leaf: &ArgMatches) -> Eject {
    Eject::Config {
        overwrite: overwrite(leaf),
    }
}

/// `--all`, else the names given.
fn selection(leaf: &ArgMatches) -> Result<Selection, clap::Error> {
    if leaf.get_flag(ALL) {
        return Ok(Selection::All);
    }
    let names = leaf.try_get_many::<String>(NAME).map_err(internal_error)?;
    Ok(Selection::Names(
        names.into_iter().flatten().cloned().collect(),
    ))
}

/// `--force`.
fn overwrite(leaf: &ArgMatches) -> Overwrite {
    if leaf.get_flag(FORCE) {
        Overwrite::Allow
    } else {
        Overwrite::Refuse
    }
}
