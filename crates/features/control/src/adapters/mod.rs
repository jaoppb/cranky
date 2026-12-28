//! The Unix socket behind the control protocol: its path, its server and its client.

mod client;
mod connection;
mod error;
mod notifications;
mod paths;
mod persistent;
mod server;
mod thread;

pub use client::{request, send};
pub use error::{ClientError, EndpointError};
pub use notifications::answered;
pub use paths::ControlPaths;
pub use persistent::PersistentClient;
pub use server::ControlEndpoint;
pub use thread::ControlThread;
