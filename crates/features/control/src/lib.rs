//! The control socket: how a command line client talks to a running bar.
//!
//! The protocol is one JSON object per line. A connection carries any number of requests, answered
//! in order and echoing the request's `id`, and can subscribe to events; a client that sends one
//! request and reads one reply, as in #162, works unchanged.

pub mod adapters;
pub mod domain;
mod error_reply;
pub mod instances;
pub mod messages;
pub mod stats;
mod store_clear;
