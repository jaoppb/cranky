//! What every case shares: the failure type and the deadline on each wait.

use std::fmt::{self, Display};
use std::future::Future;
use std::time::Duration;

/// Deadline of a single wait. No case sleeps to synchronise: it waits on
/// something observable, and gives up after this long.
pub(crate) const WAIT: Duration = Duration::from_secs(5);

/// Why a case, or the sandbox around the cases, failed.
#[derive(Debug)]
pub(crate) struct Failure(String);

impl Failure {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub(crate) type Outcome<T = ()> = Result<T, Failure>;

/// Turns an error into a [`Failure`] that says what was being attempted, and
/// an absent value into one that says what was absent.
pub(crate) trait Context<T> {
    fn context(self, what: &str) -> Outcome<T>;
}

impl<T, E: Display> Context<T> for Result<T, E> {
    fn context(self, what: &str) -> Outcome<T> {
        self.map_err(|error| Failure(format!("{what}: {error}")))
    }
}

impl<T> Context<T> for Option<T> {
    fn context(self, what: &str) -> Outcome<T> {
        self.ok_or_else(|| Failure(what.to_string()))
    }
}

/// Fails the case unless `check` holds; `message` is only built on a failure.
pub(crate) fn ensure(check: impl FnOnce() -> bool, message: impl FnOnce() -> String) -> Outcome {
    if check() {
        Ok(())
    } else {
        Err(Failure(message()))
    }
}

/// Fails the case unless `actual` equals `expected`.
pub(crate) fn ensure_eq<T: PartialEq + fmt::Debug>(
    what: &str,
    actual: &T,
    expected: &T,
) -> Outcome {
    ensure(
        || actual == expected,
        || format!("{what}: expected {expected:?}, got {actual:?}"),
    )
}

/// Awaits `future`, failing once [`WAIT`] has passed.
pub(crate) async fn within<T>(what: &str, future: impl Future<Output = T>) -> Outcome<T> {
    within_for(WAIT, what, future).await
}

/// Awaits `future`, failing once `deadline` has passed.
pub(crate) async fn within_for<T>(
    deadline: Duration,
    what: &str,
    future: impl Future<Output = T>,
) -> Outcome<T> {
    tokio::time::timeout(deadline, future)
        .await
        .map_err(|_| Failure(format!("timed out after {deadline:?} waiting for {what}")))
}

/// Writes one line to stdout; a closed pipe is not worth failing a run over, which is why this
/// is not `println!`.
pub fn say(line: std::fmt::Arguments<'_>) {
    let _ = std::io::Write::write_fmt(&mut std::io::stdout(), format_args!("{line}\n"));
}

/// Writes one line to stderr, as [`say`] does to stdout.
pub fn complain(line: std::fmt::Arguments<'_>) {
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{line}\n"));
}

/// An open, already unlinked file in the runtime directory, `length` bytes long: memory a client
/// can hand the compositor by file descriptor, with no `unsafe` and nothing left on disk.
pub(crate) fn unlinked_file(name: &str, length: u64) -> Outcome<std::fs::File> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    let path = std::path::Path::new(&runtime).join(format!("{name}-{}", std::process::id()));
    let file = std::fs::File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
        .context(&format!("create {name}"))?;
    std::fs::remove_file(&path).context(&format!("unlink {name}"))?;
    file.set_len(length).context(&format!("size {name}"))?;
    Ok(file)
}

/// Implements `Dispatch` for protocol objects of the state `$state` whose events a client never
/// looks at; `$data` is the user data of those objects.
macro_rules! ignore_events {
    ($state:ty, $data:ty: $($proxy:ty),+) => {$(
        impl wayland_client::Dispatch<$proxy, $data> for $state {
            fn event(
                _state: &mut Self,
                _proxy: &$proxy,
                _event: <$proxy as wayland_client::Proxy>::Event,
                _data: &$data,
                _connection: &wayland_client::Connection,
                _queue_handle: &wayland_client::QueueHandle<Self>,
            ) {
            }
        }
    )+};
}
pub(crate) use ignore_events;
