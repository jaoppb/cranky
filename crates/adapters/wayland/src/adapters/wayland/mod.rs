//! The Wayland client: connection, globals, layer-shell bars, popups, input dispatch and buffer
//! submission.
mod activation;
mod adapter;
mod bar_backdrop;
mod bar_canvas;
mod bar_debut;
mod bar_dismiss;
mod bar_dismiss_other;
mod bar_fade;
mod bar_geometry;
mod bar_overhang;
mod bar_resize;
mod bar_setup;
mod bar_sizing;
mod bar_slide;
mod bar_teardown;
mod bar_transition;
mod bar_visibility;
mod bar_wait;
mod children;
pub mod command;
pub mod cursor;
mod dispatch_output;
mod dispatch_pointer;
mod dispatch_registry;
mod dispatch_seat;
mod dispatch_xdg;
mod dispatch_xdg_output;
mod display_server;
mod floating_anchor;
mod floating_lifecycle;
mod floating_surface;
mod focus;
mod input_region;
pub mod keyboard;
pub mod pointer_grab;
mod popup_placement;
pub(super) mod render;
mod slide_path;
pub mod state;
mod surface_handler;
mod tooltip_anchor;
pub mod types;
mod unmap_barrier;

#[cfg(test)]
pub mod tests;

pub use adapter::{WaylandAdapter, WaylandSurfaceManager};
