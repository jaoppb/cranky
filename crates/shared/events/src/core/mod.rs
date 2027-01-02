//! Input and window-manager event types shared across features.

pub mod pointer;
pub mod router;
#[cfg(test)]
mod tests;
pub mod window;

pub use pointer::{
    InteractionEvent, PointerButton, PointerEvent, PointerSerial, ScrollAxis, ScrollDelta,
    ScrollSource, SurfaceKind, SurfaceLifecycleEvent,
};
pub use router::{InboxMessage, PointerInbox, PointerMessage, PointerRouter};
pub use window::{WindowAddress, WindowManagerEvent, WindowTitle};
