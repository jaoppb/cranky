//! The store of the notifications and the clean-up of what apps send, free of I/O and of clocks:
//! each call is given the time it needs.
mod actions;
pub mod close;
pub mod incoming;
pub mod moment;
pub mod pictures;
pub mod store;
mod text;
