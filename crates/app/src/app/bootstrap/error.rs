use crate::app::builtins::ScriptWatchError;
use crate::app::cli::{CliError, EjectError, MigrateError};
use crate::app::state::AppError;
use cranky_config::adapters::ConfigAdapterError;
use cranky_control::adapters::{ClientError, EndpointError};
use cranky_dbus::ports::DbusConnectionError;
use cranky_env::domain::InstanceNameError;
use cranky_env::ports::EnvironmentError;
use cranky_wayland::ports::DisplayServerError;
use std::process::ExitCode;
use thiserror::Error;

/// A boot-fatal failure; `main` prints its `Display` text and exits with [`BootError::exit_code`].
#[derive(Error, Debug)]
pub enum BootError {
    /// The Tokio runtime could not be built.
    #[error(transparent)]
    Runtime(std::io::Error),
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
    /// The `DBus` connection failed; not produced today, because `ZbusConnectionAdapter::connect`
    /// logs an unreachable bus and carries on.
    #[error("DBus connection required: {0}")]
    DbusConnection(DbusConnectionError),
    /// The module script directories could not be watched.
    #[error(transparent)]
    ScriptWatcher(#[from] ScriptWatchError),
    /// The instance name is missing or invalid.
    #[error(transparent)]
    Instance(#[from] InstanceNameError),
    /// The control socket cannot be taken, usually because another bar owns the instance name.
    #[error(transparent)]
    ControlEndpoint(#[from] EndpointError),
    /// A command sent to a running bar failed.
    #[error(transparent)]
    Control(#[from] ClientError),
    /// The application failed to load its modules or its loop stopped on an error.
    #[error(transparent)]
    App(#[from] AppError),
}

impl BootError {
    /// The process exit code for this failure: 3 when a command found no bar listening, 1 for
    /// every other failure.
    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::Control(ClientError::NotListening { .. }) => ExitCode::from(3),
            _ => ExitCode::FAILURE,
        }
    }
}
