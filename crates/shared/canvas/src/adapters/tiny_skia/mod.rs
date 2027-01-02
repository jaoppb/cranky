//! The production renderer: tiny-skia paints shapes and images, cosmic-text shapes and draws text.
pub mod canvas;
mod clip;
mod draw;
mod glyph;
mod halve;
pub mod measurer;
mod paint;
mod physical_box;
mod sides;
#[cfg(test)]
mod tests;
mod weight;
mod wrap;

pub use canvas::{FontDirError, PINNED_FONT_FAMILY, TinySkiaCanvasFactory};
