//! Test doubles of the audio ports and a fake Pulse server on a socket.
mod fake_port;
mod fake_server;
mod fake_writes;
pub mod frames;

pub use fake_port::{FakeAudio, FakeSessionHandle};
pub use fake_server::{Behaviour, FakePulse};
