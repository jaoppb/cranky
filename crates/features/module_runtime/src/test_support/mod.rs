//! Test doubles for the module runtime's ports.
//!
//! Senders, surface manager, canvas, layout engine, style resolver and module port, shared by the
//! unit tests of this crate and, through the `test-doubles` feature, by the tests of the crates
//! built on it.

mod canvas;
mod images;
mod module_port;
mod pipeline;
mod port_ext;
mod recording_port;
mod senders;
mod stats;

pub use canvas::*;
pub use images::*;
pub use module_port::*;
pub use pipeline::*;
pub use port_ext::*;
pub use recording_port::*;
pub use senders::*;
pub use stats::*;
