//! The per-module actor task: waits on signal, layout and pointer events, re-renders the module
//! on each monitor that needs it, and dispatches the results to the display and layout channels.
mod dispatch;
mod pointer;
mod renderer;
pub mod runner;
#[cfg(test)]
mod tests;

pub(in crate::features::module_runtime) use runner::*;
