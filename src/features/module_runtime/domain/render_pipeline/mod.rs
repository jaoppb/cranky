//! The per-module, per-monitor render pipeline: diff the script's new `VNode` tree, lay it out
//! (with any open popup, panel or tooltip), and paint it into a buffer.
pub mod context;
pub mod floating_phase;
pub mod layout_phase;
pub mod outcome;
pub mod phases;
pub mod pipeline;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_changes;
#[cfg(test)]
mod tests_inputs;
#[cfg(test)]
mod tests_layout;

pub(crate) use context::RenderServices;
pub use context::*;
pub use floating_phase::*;
pub use outcome::*;
pub(crate) use phases::{ScaledCanvasFactory, paint_pipeline};
pub use pipeline::*;
