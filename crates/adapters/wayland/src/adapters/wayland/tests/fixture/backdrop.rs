//! Backdrops for the fixture: one opened on the fake compositor, and bars that have one.

use super::Fake;
use crate::adapters::shm::ShmSource;
use crate::adapters::wayland::bar_backdrop::{Backdrop, BackdropPlace, BackdropSource};
use crate::adapters::wayland::state::WaylandState;
use std::path::Path;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;

impl Fake {
    /// A backdrop on the top layer, opened and not mapped.
    pub(in crate::adapters::wayland) fn backdrop(&self) -> Backdrop {
        let source = BackdropSource {
            compositor: &self.compositor,
            layer_shell: &self.layer_shell,
            viewporter: &self.viewporter,
            shm: ShmSource::new(&self.shm, Path::new("/tmp")),
        };
        let place = BackdropPlace {
            output: None,
            layer: Layer::Top,
        };
        Backdrop::open(&source, &place, &self.queue_handle).expect("backdrop")
    }

    /// Gives the bar at `index` of `state` a backdrop the compositor has configured at 1280x720.
    pub(in crate::adapters::wayland) fn map_backdrop_of(
        &self,
        state: &mut WaylandState,
        index: usize,
    ) {
        let mut backdrop = self.backdrop();
        backdrop.request_map();
        backdrop.on_configure(cranky_primitives::geometry::Size::new(1280, 720));
        state.bars[index].backdrop = Some(backdrop);
    }
}
