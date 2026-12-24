//! Turns a `VNode` tree into the layout engine's styled tree, resolving each node's CSS, including
//! the pseudo-classes pointer interaction sets.
pub mod anchor;
pub mod mapper;
mod resolver;
pub use resolver::{StylePass, TreeRole};
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_interaction;
#[cfg(test)]
mod tests_mapping;
#[cfg(test)]
mod tests_resolution;
