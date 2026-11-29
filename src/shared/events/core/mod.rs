//! Input and window-manager event types shared across features.

pub mod pointer;
pub mod router;
#[cfg(test)]
mod tests;
pub mod window;

pub(crate) use pointer::{
    InteractionEvent, PointerButton, PointerEvent, PointerSerial, ScrollAxis, ScrollDelta,
    SurfaceKind, SurfaceLifecycleEvent,
};
pub(crate) use router::{PointerInbox, PointerMessage, PointerRouter};
pub(crate) use window::{WindowAddress, WindowManagerEvent, WindowTitle};
