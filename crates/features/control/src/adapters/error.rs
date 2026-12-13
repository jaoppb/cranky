use crate::domain::ErrorReply;
use std::path::PathBuf;
use thiserror::Error;

/// Why a bar could not take its control socket.
#[derive(Error, Debug)]
pub enum EndpointError {
    /// The socket directory cannot be created or made private.
    #[error("cannot prepare the control socket directory {path}: {source}")]
    Directory {
        /// The directory.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },
    /// The socket directory exists but is not a directory, or belongs to someone else.
    #[error("{path} is not a directory of yours, so cranky will not put its control socket there")]
    UnsafeDirectory {
        /// The directory.
        path: PathBuf,
    },
    /// The lock file cannot be opened or locked.
    #[error("cannot lock {path}: {source}")]
    Lock {
        /// The lock file.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },
    /// Another bar owns the name.
    #[error(
        "another cranky is already running as instance \"{instance}\" ({path}); \
         give this one another name with --instance <name> or CRANKY_INSTANCE"
    )]
    AlreadyRunning {
        /// The instance name.
        instance: String,
        /// The socket of the running bar.
        path: PathBuf,
    },
    /// The socket cannot be replaced or bound.
    #[error("cannot listen on {path}: {source}")]
    Bind {
        /// The socket.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },
}

/// Why a command did not reach a bar, or what the bar answered instead of `ok`.
#[derive(Error, Debug)]
pub enum ClientError {
    /// Nothing listens on the socket: no file, or one a crashed bar left behind.
    #[error("no cranky instance is listening on {path}; is it running, and is --instance right?")]
    NotListening {
        /// The socket that was tried.
        path: PathBuf,
    },
    /// The conversation with the bar failed.
    #[error("cannot talk to the cranky instance on {path}: {source}")]
    Conversation {
        /// The socket.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },
    /// The bar answered with something that is not a reply.
    #[error("the cranky instance on {path} sent an answer this client does not understand")]
    BadReply {
        /// The socket.
        path: PathBuf,
    },
    /// The bar closed the connection.
    #[error("the cranky instance on {path} closed the connection")]
    Closed {
        /// The socket.
        path: PathBuf,
    },
    /// The bar understood the command and refused it.
    #[error("the cranky instance refused the command: {0}")]
    Rejected(ErrorReply),
}
