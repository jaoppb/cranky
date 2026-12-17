//! The D-Bus MPRIS adapter: discovers `org.mpris.MediaPlayer2.*` names and follows each
//! player's properties.
pub mod control;
mod player;
pub mod watcher;

pub use watcher::ZbusMprisAdapter;
#[cfg(test)]
mod tests;
