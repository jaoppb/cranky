use crate::app::builtins::ScriptWatchError;
use crate::app::cli::{CliError, EjectError, MigrateError};
use crate::app::saved_data::ClearError;
use crate::app::state::AppError;
use cranky_config::adapters::ConfigAdapterError;
use cranky_control::adapters::{ClientError, EndpointError};
use cranky_control::domain::ErrorCode;
use cranky_env::ports::EnvironmentError;
use cranky_store::domain::ListError;
use cranky_wayland::ports::DisplayServerError;
use std::error::Error;
use std::process::ExitCode;
use thiserror::Error;

/// A boot-fatal failure; `main` prints its [`BootError::report`] and exits with [`BootError::exit_code`].
#[derive(Error, Debug)]
pub enum BootError {
    /// The Tokio runtime could not be built.
    #[error(transparent)]
    Runtime(std::io::Error),
    /// The stop signals could not be handled: the signal thread's runtime, a registration or the
    /// thread itself failed.
    #[error("Cannot handle the stop signals: {0}")]
    Signals(std::io::Error),
    /// A required environment variable is unset or not valid Unicode.
    #[error(transparent)]
    Environment(#[from] EnvironmentError),
    /// The configuration could not be loaded or watched.
    #[error(transparent)]
    Config(#[from] ConfigAdapterError),
    /// The command line could not be turned into an environment.
    #[error(transparent)]
    Cli(#[from] CliError),
    /// The output of a read-only command could not be written to stdout.
    #[error("Cannot write to stdout: {0}")]
    Output(std::io::Error),
    /// An eject command refused or failed to write.
    #[error(transparent)]
    Eject(#[from] EjectError),
    /// `config migrate` refused or failed.
    #[error(transparent)]
    Migrate(#[from] MigrateError),
    /// `config check` found problems, which it has printed.
    #[error("The setup has {problems} problem(s)")]
    Check {
        /// How many problems were found.
        problems: usize,
    },
    /// The Wayland connection could not be set up.
    #[error(transparent)]
    DisplayServer(#[from] DisplayServerError),
    /// The module script directories could not be watched.
    #[error(transparent)]
    ScriptWatcher(#[from] ScriptWatchError),
    /// The control socket cannot be taken, usually because another bar owns the instance name.
    #[error(transparent)]
    ControlEndpoint(#[from] EndpointError),
    /// The thread that serves the control socket could not be started.
    #[error("the control socket's thread could not start: {0}")]
    ControlThread(#[source] std::io::Error),
    /// A command sent to a running bar failed.
    #[error(transparent)]
    Control(#[from] ClientError),
    /// The running bar does not know the `module stats` command.
    #[error("the running bar is older than this client and has no stats; restart it")]
    OlderBar,
    /// The running bar does not know the `notifications` commands.
    #[error(
        "the running bar is older than this client and has no notification commands; restart it"
    )]
    OlderBarWithoutNotifications,
    /// The running bar does not know `store clear`.
    #[error("the running bar is older than this client and cannot clear saved data; restart it")]
    OlderBarWithoutStore,
    /// The folder of saved data could not be listed.
    #[error(transparent)]
    SavedFiles(#[from] ListError),
    /// `store clear` with no bar running refused its target.
    #[error(transparent)]
    Clear(#[from] ClearError),
    /// A file of saved data stayed.
    #[error("not every file was deleted: {0}")]
    NotCleared(String),
    /// The application failed to load its modules or its loop stopped on an error.
    #[error(transparent)]
    App(#[from] AppError),
}

impl BootError {
    /// The failure as one line: its message, then each cause the chain of sources holds, joined
    /// by `: `, so a boot failure says what failed and why.
    #[must_use]
    pub fn report(&self) -> String {
        render_chain(self)
    }

    /// The process exit code for this failure: 3 when a command found no bar listening, 1 for
    /// every other failure.
    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::Control(ClientError::NotListening { .. }) => ExitCode::from(3),
            _ => ExitCode::FAILURE,
        }
    }
}

/// The failure of `module stats`: a bar that answered `unknown_command` is an older bar, and
/// any other failure stays as it is.
pub(super) fn older_bar(error: BootError) -> BootError {
    match error {
        BootError::Control(ClientError::Rejected(reply))
            if reply.code() == ErrorCode::UnknownCommand.as_str() =>
        {
            BootError::OlderBar
        }
        other => other,
    }
}

/// [`older_bar`] for the `notifications` commands.
pub(super) fn older_bar_without_notifications(error: BootError) -> BootError {
    match older_bar(error) {
        BootError::OlderBar => BootError::OlderBarWithoutNotifications,
        other => other,
    }
}

/// [`older_bar`] for `store clear`.
pub(super) fn older_bar_without_store(error: BootError) -> BootError {
    match older_bar(error) {
        BootError::OlderBar => BootError::OlderBarWithoutStore,
        other => other,
    }
}

/// `error`'s message followed by each cause down its chain of sources, joined by `: `; a cause
/// whose text already ends the message is not repeated.
fn render_chain(error: &dyn Error) -> String {
    let mut report = error.to_string();
    let mut cause = error.source();
    while let Some(source) = cause {
        let text = source.to_string();
        if !report.ends_with(&text) {
            report.push_str(": ");
            report.push_str(&text);
        }
        cause = source.source();
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_control::domain::ErrorReply;

    #[derive(Error, Debug)]
    #[error("outer")]
    struct Outer(#[source] Middle);

    #[derive(Error, Debug)]
    #[error("middle")]
    struct Middle(#[source] std::io::Error);

    #[test]
    fn test_the_report_lists_the_message_then_each_cause() {
        let root = std::io::Error::other("root cause");

        let report = render_chain(&Outer(Middle(root)));

        assert_eq!(report, "outer: middle: root cause");
    }

    #[derive(Error, Debug)]
    #[error("Cannot read: {0}")]
    struct Echo(#[source] std::io::Error);

    fn rejected(code: ErrorCode) -> BootError {
        BootError::Control(ClientError::Rejected(ErrorReply::new(code, "no")))
    }

    #[test]
    fn test_an_unknown_command_means_an_older_bar_and_exits_with_one() {
        let error = older_bar(rejected(ErrorCode::UnknownCommand));

        assert_eq!(
            error.report(),
            "the running bar is older than this client and has no stats; restart it"
        );
        assert_eq!(
            format!("{:?}", error.exit_code()),
            format!("{:?}", ExitCode::FAILURE)
        );
    }

    #[test]
    fn test_another_failure_of_stats_keeps_its_own_message_and_exit_code() {
        let refused = older_bar(rejected(ErrorCode::UnknownModule));
        assert!(
            refused.report().contains("unknown_module"),
            "{}",
            refused.report()
        );

        let path = std::path::PathBuf::from("/run/cranky.sock");
        let absent = older_bar(BootError::Control(ClientError::NotListening { path }));
        assert_eq!(
            format!("{:?}", absent.exit_code()),
            format!("{:?}", ExitCode::from(3))
        );
    }

    #[test]
    fn test_a_cause_the_message_already_ends_with_is_not_repeated() {
        let report = render_chain(&Echo(std::io::Error::other("root cause")));

        assert_eq!(report, "Cannot read: root cause");
    }
}
