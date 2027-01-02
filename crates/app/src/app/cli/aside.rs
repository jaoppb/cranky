//! The dry remarks of the command line: a line of its own on stderr, after the fact, for a person
//! at a terminal and never for a program.
use super::{Cli, Command, Format, Inspect, StoreCommand};
use cranky_config::adapters::ConfigAdapter;
use cranky_config::domain::{RemarkSeed, Wording};
use cranky_config::ports::FontValidatorPort;
use cranky_env::domain::AppEnvironment;
use cranky_env::ports::EnvironmentPort;
use std::io::IsTerminal;

/// The remarks that may follow a failed command.
pub(in crate::app) const FAILED: [&str; 2] =
    ["well. that happened.", "I would love to help. I can't."];
/// The remark that may follow a `config check` with no problem.
pub(in crate::app) const VALID: [&str; 1] = ["do not get used to it."];
/// The remark that may follow a `config migrate` with nothing to do.
pub(in crate::app) const NOTHING_TO_MIGRATE: [&str; 1] = ["a rare day off."];

/// Who reads what a command writes to stderr.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Reader {
    /// Somebody at a terminal.
    Person,
    /// A pipe, a log, or a caller that asked for JSON.
    Program,
}

impl Reader {
    /// The reader of stderr for a command printing as `format` says, `None` for a command with
    /// no format.
    pub(in crate::app) fn of_stderr(format: Option<Format>) -> Self {
        if format != Some(Format::Json) && std::io::stderr().is_terminal() {
            Self::Person
        } else {
            Self::Program
        }
    }
}

/// The line, newline included, that `reader` gets after a fact: one of `remarks` as `wording`
/// picks it; empty for a program or with remarks hidden.
pub(in crate::app) fn line(wording: Wording, reader: Reader, remarks: &[&str]) -> String {
    match (reader, wording.remark(remarks)) {
        (Reader::Person, Some(remark)) => format!("{remark}\n"),
        _ => String::new(),
    }
}

/// A validator that accepts every font family: only the wording is read.
struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// The wording the config file `env` names asks for; with remarks shown when it cannot be read.
fn wording_of(cli: &Cli, env: AppEnvironment) -> Wording {
    let loaded = cli.apply_lenient(env).ok().and_then(|env| {
        ConfigAdapter::new(AnyFont, &env)
            .load_with_unknown_keys()
            .ok()
    });
    loaded.map_or_else(
        || Wording::default().with_seed(RemarkSeed::roll()),
        |(config, _)| config.wording(),
    )
}

impl Cli {
    /// The line, if any, to write to stderr after what this command said, with one of `remarks`.
    pub(in crate::app) fn aside(&self, remarks: &[&str]) -> String {
        let reader = Reader::of_stderr(self.command().format());
        if reader == Reader::Program {
            return String::new();
        }
        let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
        env_adapter.read_environment().map_or_else(
            |_| String::new(),
            |env| line(wording_of(self, env), reader, remarks),
        )
    }
}

impl Command {
    /// The output format the command was asked for, when it takes one.
    const fn format(&self) -> Option<Format> {
        match self {
            Self::Instances(format)
            | Self::Stats(_, format)
            | Self::Notifications(_, format)
            | Self::Store(StoreCommand::List(format))
            | Self::Check(format)
            | Self::Inspect(
                Inspect::ModuleList(format)
                | Inspect::StyleList(format)
                | Inspect::LibList(format)
                | Inspect::ImageList(format)
                | Inspect::ConfigPaths(format),
            ) => Some(*format),
            Self::Run
            | Self::Control(_)
            | Self::Events(_)
            | Self::Eject(_)
            | Self::Migrate(_)
            | Self::Store(StoreCommand::Clear(_)) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::Remarks;
    use cranky_test_utils::TestHome;

    fn parsed(args: &[&str]) -> Cli {
        Cli::try_parse_from(args.iter().copied()).unwrap()
    }

    #[test]
    fn only_a_person_gets_the_remark_and_only_while_remarks_are_shown() {
        let shown = Wording::default();
        let hidden = shown.with_remarks(Remarks::Hidden);
        assert_eq!(
            line(shown, Reader::Person, &VALID),
            "do not get used to it.\n"
        );
        assert_eq!(line(shown, Reader::Program, &VALID), "");
        assert_eq!(line(hidden, Reader::Person, &VALID), "");
    }

    #[test]
    fn a_command_asked_for_json_is_read_by_a_program() {
        let json = parsed(&["cranky", "config", "check", "--json"]);
        assert_eq!(json.command().format(), Some(Format::Json));
        assert_eq!(Reader::of_stderr(json.command().format()), Reader::Program);
        assert_eq!(
            parsed(&["cranky", "module", "list", "--json"])
                .command()
                .format(),
            Some(Format::Json)
        );
        assert_eq!(
            parsed(&["cranky", "image", "list", "--json"])
                .command()
                .format(),
            Some(Format::Json)
        );
        assert_eq!(parsed(&["cranky"]).command().format(), None);
    }

    #[test]
    fn the_config_file_hides_remarks_and_an_unreadable_one_shows_them() {
        let home = TestHome::new("aside");
        let file = home.path().join("config.toml");
        let cli = parsed(&["cranky", "--config", file.to_str().unwrap()]);
        std::fs::write(&file, "[wording]\nremarks = false\n").unwrap();
        let env = home.fresh_env();
        assert_eq!(wording_of(&cli, env).remarks(), Remarks::Hidden);
        std::fs::write(&file, "not = = toml").unwrap();
        assert_eq!(wording_of(&cli, home.fresh_env()).remarks(), Remarks::Shown);
    }
}
