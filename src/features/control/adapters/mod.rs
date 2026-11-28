//! The Unix socket behind the control protocol: its path, its server and its client.

mod client;
mod endpoint;
mod error;
mod paths;
mod server;
mod socket_dir;

pub use client::send;
pub use endpoint::ControlEndpoint;
pub use error::{ClientError, EndpointError};
pub use paths::ControlPaths;
