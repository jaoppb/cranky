//! The control socket at boot: taking the instance name, serving the socket, and the commands
//! that talk to a running bar.

use super::BootError;
use cranky_control::adapters::{ControlEndpoint, ControlPaths, request, send};
use cranky_control::domain::{ControlCommand, ControlRequest};
use cranky_control::instances::Answer;
use cranky_env::domain::AppEnvironment;
use tokio::sync::mpsc;

/// How many commands from clients wait for the application; more are answered `busy`.
const REQUEST_CAPACITY: usize = 16;

/// The control socket paths of the instance `app_env` names.
///
/// # Errors
///
/// Returns [`BootError::Instance`] when no instance name was given and `WAYLAND_DISPLAY` is
/// unset or invalid.
fn paths_of(app_env: &AppEnvironment) -> Result<ControlPaths, BootError> {
    Ok(ControlPaths::new(
        app_env.xdg_runtime_dir(),
        &app_env.instance()?,
    ))
}

/// Takes the instance name for this bar, which is what stops a second bar from starting on the
/// same one.
///
/// # Errors
///
/// Returns a [`BootError`] when the name is invalid or taken, or the socket cannot be set up.
pub(super) fn claim_instance(app_env: &AppEnvironment) -> Result<ControlEndpoint, BootError> {
    let instance = app_env.instance()?;
    let paths = ControlPaths::new(app_env.xdg_runtime_dir(), &instance);
    Ok(ControlEndpoint::bind(&paths, &instance)?)
}

/// Starts serving `endpoint` and returns the receiver of the commands clients send.
pub(super) fn serve(endpoint: ControlEndpoint) -> mpsc::Receiver<ControlRequest> {
    let (requests_tx, requests_rx) = mpsc::channel(REQUEST_CAPACITY);
    drop(endpoint.serve(requests_tx));
    requests_rx
}

/// Sends `command` to the running bar of the instance `app_env` names.
///
/// # Errors
///
/// Returns a [`BootError`] when the instance name is invalid, no bar listens, or the bar
/// refuses the command.
pub(super) fn send_command(
    app_env: &AppEnvironment,
    command: &ControlCommand,
) -> Result<(), BootError> {
    Ok(send(&paths_of(app_env)?, command)?)
}

/// Sends `command` to the running bar of the instance `app_env` names and returns what it
/// answers with.
///
/// # Errors
///
/// Returns a [`BootError`] when the instance name is invalid, no bar listens, or the bar
/// refuses the command.
pub(super) fn request_answer(
    app_env: &AppEnvironment,
    command: &ControlCommand,
) -> Result<Answer, BootError> {
    Ok(request(&paths_of(app_env)?, command)?)
}
