//! The default audio output and input of the machine, read from an audio server and published to
//! the signal hub.
pub mod adapters;
pub mod domain;
pub mod ports;
#[cfg(any(test, feature = "test-doubles"))]
pub mod test_support;
