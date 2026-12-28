//! The values Cranky keeps across restarts: grouped by owner, held in memory and, by the file
//! store, written to one JSON file per owner.
//!
//! A part of Cranky takes a [`ports::Store`], opens its owner once and keeps the handle.

pub mod adapters;
pub mod domain;
pub mod ports;
