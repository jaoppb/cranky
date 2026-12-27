//! The control socket at boot: taking the instance name, serving the socket, and the commands
//! that talk to a running bar.

use super::BootError;
use crate::app::cli::BAR_DEPRECATION;
use cranky_control::adapters::{
    ClientError, ControlEndpoint, ControlPaths, ControlThread, PersistentClient, request, send,
};
use cranky_control::domain::{ControlCommand, ControlRequest};
use cranky_control::instances::Answer;
use cranky_control::messages::{ControlEvent, Event};
use cranky_control::stats::StatsSource;
use cranky_env::domain::AppEnvironment;
use cranky_events::signals::SignalHub;
use std::io::Write;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};

/// How many commands from clients wait for the application; more are answered `busy`.
const REQUEST_CAPACITY: usize = 16;

/// How many events a subscribed client can be behind by before it is disconnected.
const EVENT_CAPACITY: usize = 64;

/// The control socket paths of the instance `app_env` names.
fn paths_of(app_env: &AppEnvironment) -> ControlPaths {
    ControlPaths::new(app_env.xdg_runtime_dir(), &app_env.instance())
}

/// Takes the instance name for this bar, which is what stops a second bar from starting on the
/// same one.
///
/// # Errors
///
/// Returns a [`BootError`] when the name is taken or the socket cannot be set up.
pub(super) fn claim_instance(app_env: &AppEnvironment) -> Result<ControlEndpoint, BootError> {
    Ok(ControlEndpoint::bind(
        &paths_of(app_env),
        &app_env.instance(),
    )?)
}

/// What `serve` hands back: the receiver of the commands clients send, the sender of the events
/// subscribed clients hear, and the thread that serves the socket, which stops when dropped.
pub(super) type Served = (
    (
        mpsc::Receiver<ControlRequest>,
        broadcast::Sender<ControlEvent>,
    ),
    ControlThread,
);

/// Starts serving `endpoint` on a thread of its own, which answers `module.stats` and
/// `notifications.*` from `sources` whatever the bar is doing and hands every other command to
/// the bar.
///
/// # Errors
///
/// Returns a [`BootError`] when the thread cannot be started.
pub(super) fn serve(
    endpoint: ControlEndpoint,
    sources: (Arc<dyn StatsSource>, Arc<SignalHub>),
) -> Result<Served, BootError> {
    let (requests_tx, requests_rx) = mpsc::channel(REQUEST_CAPACITY);
    let (events_tx, _events_rx) = broadcast::channel(EVENT_CAPACITY);
    let thread = endpoint
        .serve_on_thread((requests_tx, events_tx.clone()), sources)
        .map_err(BootError::ControlThread)?;
    Ok(((requests_rx, events_tx), thread))
}

/// Sends `command` to the running bar of the instance `app_env` names.
///
/// # Errors
///
/// Returns a [`BootError`] when no bar listens, or the bar
/// refuses the command.
pub(super) fn send_command(
    app_env: &AppEnvironment,
    command: &ControlCommand,
) -> Result<(), BootError> {
    warn_of_deprecation(command);
    Ok(send(&paths_of(app_env), command)?)
}

/// Says on stderr that `command` was spelled the deprecated way, when it was; stdout and the
/// exit code are left alone.
fn warn_of_deprecation(command: &ControlCommand) {
    if matches!(command, ControlCommand::Bar(..)) {
        let _ = std::io::stderr().write_all(BAR_DEPRECATION.as_bytes());
    }
}

/// Sends `command` to the running bar of the instance `app_env` names and returns what it
/// answers with.
///
/// # Errors
///
/// Returns a [`BootError`] when no bar listens, or the bar
/// refuses the command.
pub(super) fn request_answer(
    app_env: &AppEnvironment,
    command: &ControlCommand,
) -> Result<Answer, BootError> {
    Ok(request(&paths_of(app_env), command)?)
}

/// Subscribes to `topics` on the running bar of the instance `app_env` names and writes each
/// event it sends to stdout, one line each, until the bar goes away.
///
/// # Errors
///
/// Returns a [`BootError`] when no bar listens, the bar refuses
/// the topics or closes the connection, or stdout cannot be written.
pub(super) fn stream_events(app_env: &AppEnvironment, topics: &[String]) -> Result<(), BootError> {
    let mut client = PersistentClient::connect(&paths_of(app_env))?;
    client.subscribe(topics)?;
    let mut stdout = std::io::stdout().lock();
    write_events(|| client.next_event(), &mut stdout)
}

/// Writes every event `next` yields to `out` as the line the bar sent, flushed at once, until
/// `next` fails. A closed output ends the stream without an error.
///
/// # Errors
///
/// Returns the error `next` ends with, or [`BootError::Output`] when `out` cannot be written.
fn write_events(
    mut next: impl FnMut() -> Result<Event, ClientError>,
    out: &mut impl Write,
) -> Result<(), BootError> {
    loop {
        let event = next()?;
        let written = writeln!(out, "{}", event.raw()).and_then(|()| out.flush());
        match written {
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => return Ok(()),
            Err(error) => return Err(BootError::Output(error)),
            Ok(()) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_control::messages::decode_event;

    fn event(bar: &str) -> Event {
        let line = format!(
            r#"{{"event":"bar.visibility","data":{{"bar":"{bar}","output":"DP-1","visible":true}}}}"#
        );
        decode_event(line.as_bytes()).unwrap()
    }

    /// An output that fails with `kind` on every write.
    struct Failing(std::io::ErrorKind);

    impl Write for Failing {
        fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
            Err(self.0.into())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(self.0.into())
        }
    }

    #[test]
    fn test_each_event_is_written_as_its_line_until_the_bar_closes() {
        let mut queue = vec![event("two"), event("one")];
        let mut out = Vec::new();
        let outcome = write_events(
            || {
                queue.pop().ok_or_else(|| ClientError::Closed {
                    path: "bar.sock".into(),
                })
            },
            &mut out,
        );
        assert!(matches!(
            outcome,
            Err(BootError::Control(ClientError::Closed { .. }))
        ));
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines.first().unwrap().contains(r#""bar":"one""#));
        assert!(lines.last().unwrap().contains(r#""bar":"two""#));
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn test_a_closed_pipe_ends_the_stream_quietly_and_other_write_errors_fail() {
        let next = || Ok(event("main"));
        let quiet = write_events(next, &mut Failing(std::io::ErrorKind::BrokenPipe));
        assert!(quiet.is_ok());
        let loud = write_events(next, &mut Failing(std::io::ErrorKind::PermissionDenied));
        assert!(matches!(loud, Err(BootError::Output(_))));
    }
}
