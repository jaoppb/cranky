//! The D-Bus MPRIS adapter: discovers `org.mpris.MediaPlayer2.*` names and follows each
//! player's properties.
pub mod control;
mod control_plan;
mod player;
mod position;
mod publisher;
mod requests;
pub mod watcher;

pub use requests::{MprisRequests, Request};
pub use watcher::ZbusMprisAdapter;
#[cfg(test)]
mod tests;
