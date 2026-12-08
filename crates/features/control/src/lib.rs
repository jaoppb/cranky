//! The control socket: how a command line client talks to a running bar.
//!
//! The protocol is one JSON object per line, one request per connection, as decided in #162.

pub mod adapters;
pub mod domain;
pub mod instances;
