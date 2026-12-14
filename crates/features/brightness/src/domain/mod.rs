//! What a backlight is and which output it lights.
mod backlight;
mod mapping;

pub use backlight::{Backlight, connector_of};
pub use mapping::{assign, is_internal};
