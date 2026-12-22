//! The connected outputs `config check` reads, waited for only so long.

use std::fmt::Display;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// How long the check waits for the compositor.
pub(super) const WAIT: Duration = Duration::from_secs(2);

/// The connected outputs, or why they are not known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outputs {
    /// The names of the connected outputs.
    Read(Vec<String>),
    /// The reason they were not read.
    NotRead(String),
}

impl Outputs {
    /// The names, when they were read.
    pub(super) fn names(&self) -> Option<&[String]> {
        match self {
            Self::Read(names) => Some(names),
            Self::NotRead(_) => None,
        }
    }
}

/// What `reader` gives within `wait`. It runs on a thread of its own, which a reader that never
/// answers keeps until the process ends.
pub(super) fn read<E: Display>(
    reader: impl FnOnce() -> Result<Vec<String>, E> + Send + 'static,
    wait: Duration,
) -> Outputs {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("outputs".to_owned())
        .spawn(move || tx.send(reader().map_err(|error| error.to_string())));
    if let Err(error) = spawned {
        return Outputs::NotRead(error.to_string());
    }
    match rx.recv_timeout(wait) {
        Ok(Ok(names)) => Outputs::Read(names),
        Ok(Err(reason)) => Outputs::NotRead(reason),
        Err(RecvTimeoutError::Timeout) => Outputs::NotRead("timed out".to_owned()),
        Err(RecvTimeoutError::Disconnected) => Outputs::NotRead("the read failed".to_owned()),
    }
}
