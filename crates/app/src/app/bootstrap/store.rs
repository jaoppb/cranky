//! `cranky store`: what is saved, read from disk, and clearing it, through the running bar when
//! there is one.

use super::{BootError, control, error, print_output};
use crate::app::cli::{Cli, StoreCommand, render_cleared, render_saved_files};
use crate::app::saved_data;
use cranky_control::adapters::ClientError;
use cranky_control::domain::{ClearReport, ClearTarget, ControlCommand};
use cranky_control::instances::Answer;
use cranky_env::domain::AppEnvironment;
use cranky_env::ports::EnvironmentPort;
use cranky_store::adapters::{FileStore, saved_files};

/// Runs `command` on the saved data of the instance the command line `cli` names.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment or the saved files cannot be read, the running
/// bar refuses or does not answer, or a file cannot be deleted.
pub(super) fn run(cli: &Cli, command: &StoreCommand) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let app_env = cli.apply(env_adapter.read_environment()?)?;
    match command {
        StoreCommand::List(format) => {
            let files = saved_files(&app_env.state_dir())?;
            print_output(&render_saved_files(&files, *format))
        }
        StoreCommand::Clear(target) => clear(&app_env, target),
    }
}

/// Clears `target` and prints the owners cleared.
fn clear(app_env: &AppEnvironment, target: &ClearTarget) -> Result<(), BootError> {
    let command = ControlCommand::StoreClear(target.clone());
    let report = match control::request_answer(app_env, &command) {
        Ok(Answer::Cleared(report)) => report,
        Ok(_) => return Ok(()),
        // Only a running bar writes the files, so with none they are deleted here.
        Err(BootError::Control(ClientError::NotListening { .. })) => clear_files(app_env, target)?,
        Err(failure) => return Err(error::older_bar_without_store(failure)),
    };
    print_output(&render_cleared(&report))?;
    failures_of(&report)
}

/// Clears `target` from the files, with no bar running.
fn clear_files(app_env: &AppEnvironment, target: &ClearTarget) -> Result<ClearReport, BootError> {
    let store = FileStore::new(&app_env.state_dir());
    Ok(saved_data::clear(&store, target)?.into_report())
}

/// An error naming the owners that keep a file, if any does.
fn failures_of(report: &ClearReport) -> Result<(), BootError> {
    if report.failures().is_empty() {
        return Ok(());
    }
    Err(BootError::NotCleared(report.failures().join("; ")))
}
