//! The notifications of the session: what apps sent, held in memory for the notification service
//! to publish to the signal hub.
pub mod adapters;
pub mod domain;
pub mod ports;
#[cfg(any(test, feature = "test-doubles"))]
pub mod test_support;
