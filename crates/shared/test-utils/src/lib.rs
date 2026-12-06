//! The helpers every crate's tests share: a test runtime, a throwaway home, pixel assertions and
//! log capture. Only ever a dev-dependency.

mod home;
mod logs;
mod pixels;
mod runtime;

pub use home::TestHome;
pub use logs::capture_logs;
pub use pixels::get_pixel_color;
pub use runtime::block_on;
pub use tiny_skia;
