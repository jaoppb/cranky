//! The per-module actor task: waits on signal, layout and pointer events, re-renders the module
//! on each monitor that needs it, and dispatches the results to the display and layout channels.
mod cursor;
mod dispatch;
mod monitor_sizes;
mod pointer;
mod process_watch;
mod renderer;
pub mod runner;
#[cfg(test)]
mod tests;

pub(crate) use runner::*;
