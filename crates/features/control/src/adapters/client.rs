use super::error::ClientError;
use super::paths::ControlPaths;
use crate::domain::{
    ControlCommand, MAX_LINE_BYTES, MAX_LIST_REPLY_BYTES, decode_reply, encode_request,
};
use crate::instances::Answer;
use cranky_events::state::notification_command::NotificationCommand;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// How long the bar gets to answer before the client gives up.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// Sends `command` to the bar listening at `paths` and waits for its answer, which only says the
/// command was accepted, not that it finished.
///
/// # Errors
///
/// Returns [`ClientError::NotListening`] when no bar listens on the socket,
/// [`ClientError::Rejected`] when the bar refuses the command, and another [`ClientError`] when
/// the conversation fails.
pub fn send(paths: &ControlPaths, command: &ControlCommand) -> Result<(), ClientError> {
    request(paths, command).map(|_answer| ())
}

/// Sends `command` like [`send`] and returns what the bar answered it with, such as the module
/// instances a query asked for.
///
/// # Errors
///
/// The same as [`send`].
pub fn request(paths: &ControlPaths, command: &ControlCommand) -> Result<Answer, ClientError> {
    let io_error = |source| ClientError::Conversation {
        path: paths.socket().to_path_buf(),
        source,
    };
    let mut stream = connect(paths)?;
    stream
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .map_err(io_error)?;
    stream
        .set_write_timeout(Some(REPLY_TIMEOUT))
        .map_err(io_error)?;
    stream
        .write_all(encode_request(command).as_bytes())
        .map_err(io_error)?;
    let line = read_reply_line(stream, reply_limit(command)).map_err(io_error)?;
    match decode_reply(&line) {
        Some(Ok(answer)) => Ok(answer),
        Some(Err(reply)) => Err(ClientError::Rejected(reply)),
        None => Err(ClientError::BadReply {
            path: paths.socket().to_path_buf(),
        }),
    }
}

/// Connects to the socket; a missing file and a refused connection both mean no bar listens.
fn connect(paths: &ControlPaths) -> Result<UnixStream, ClientError> {
    UnixStream::connect(paths.socket()).map_err(|source| match source.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => ClientError::NotListening {
            path: paths.socket().to_path_buf(),
        },
        _ => ClientError::Conversation {
            path: paths.socket().to_path_buf(),
            source,
        },
    })
}

/// The longest reply line `command` is answered with.
const fn reply_limit(command: &ControlCommand) -> usize {
    match command {
        ControlCommand::Notifications(NotificationCommand::List)
        | ControlCommand::StoreClear(_) => MAX_LIST_REPLY_BYTES,
        _ => MAX_LINE_BYTES,
    }
}

/// The reply line, read up to `limit` bytes.
fn read_reply_line(stream: UnixStream, limit: usize) -> std::io::Result<Vec<u8>> {
    let limit = u64::try_from(limit).unwrap_or(u64::MAX);
    let mut reader = BufReader::new(stream.take(limit));
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line)?;
    Ok(line)
}
