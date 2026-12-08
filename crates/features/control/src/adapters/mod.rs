//! The Unix socket behind the control protocol: its path, its server and its client.

mod client;
mod error;
mod paths;
mod server;

pub use client::{request, send};
pub use error::{ClientError, EndpointError};
pub use paths::ControlPaths;
pub use server::ControlEndpoint;
