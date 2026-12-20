//! The directories Cranky keeps private to the user: the control sockets and the state of each
//! instance.
mod error;
mod private_dir;

pub use error::PrivateDirError;
pub use private_dir::ensure_private;
