//! Runs each loaded script module as its own actor.
//!
//! Holds the port every scripting engine implements, the per-module event loop, and the render
//! pipeline that turns a module's `VNode` tree into a painted buffer per monitor.

pub mod adapters;
pub mod application;
pub mod domain;
pub mod ports;

#[cfg(any(test, feature = "test-doubles"))]
pub mod test_support;
