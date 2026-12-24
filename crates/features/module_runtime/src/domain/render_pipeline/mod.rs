//! The per-module, per-monitor render pipeline: diff the script's new `VNode` tree, lay it out
//! (with any open popup, panel or tooltip), and paint it into a buffer.
pub mod context;
pub mod floating_phase;
pub mod layout_phase;
pub mod outcome;
mod pass_log;
pub mod phases;
pub mod pipeline;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_changes;
#[cfg(test)]
mod tests_images;
#[cfg(test)]
mod tests_inputs;
#[cfg(test)]
mod tests_layout;
#[cfg(test)]
mod tests_outcome;
#[cfg(test)]
mod tests_stats;

pub use context::*;
pub use floating_phase::*;
pub use outcome::*;
pub use phases::paint_floating;
pub use pipeline::*;
