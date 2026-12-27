//! The runtime state of each placed bar, which outlives every surface and module of that bar, and
//! the channels of the [`SignalHub`] that carry it.

use super::hub::SignalHub;
use cranky_config::domain::Visibility;
use cranky_primitives::geometry::Size;
use cranky_primitives::{BarName, MonitorId};
use std::collections::HashMap;
use tokio::sync::watch;

/// A bar on one output: the key its runtime state is kept under.
///
/// It names the bar and the output, never a module, so the state stays valid when a reload
/// rebuilds every bar and module.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BarSite {
    bar: BarName,
    output: MonitorId,
}

impl BarSite {
    /// The site of `bar` on `output`.
    #[must_use]
    pub const fn new(bar: BarName, output: MonitorId) -> Self {
        Self { bar, output }
    }

    /// The bar.
    #[must_use]
    pub const fn bar(&self) -> &BarName {
        &self.bar
    }

    /// The output the bar is placed on.
    #[must_use]
    pub const fn output(&self) -> &MonitorId {
        &self.output
    }
}

/// What the bar at one [`BarSite`] is doing right now, as opposed to what its config says.
///
/// Only the visibility is kept for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarState {
    visibility: Visibility,
}

impl BarState {
    /// A state with `visibility`.
    #[must_use]
    pub const fn new(visibility: Visibility) -> Self {
        Self { visibility }
    }

    /// Whether the bar is shown or hidden.
    #[must_use]
    pub const fn visibility(&self) -> Visibility {
        self.visibility
    }

    /// This state with `visibility` instead.
    #[must_use]
    pub const fn with_visibility(self, visibility: Visibility) -> Self {
        Self { visibility }
    }
}

/// The size the compositor last configured each placed surface to, in logical pixels; a surface
/// not yet configured has no entry.
pub type SurfaceSizesMap = HashMap<BarSite, Size>;

/// The state of every placed bar, one entry per bar and output it is placed on.
pub type BarStatesMap = HashMap<BarSite, BarState>;

impl SignalHub {
    /// A sender that replaces the state of every placed bar.
    #[must_use]
    pub fn bars_tx(&self) -> watch::Sender<BarStatesMap> {
        self.bars.0.clone()
    }

    /// A receiver that follows the state of every placed bar.
    #[must_use]
    pub fn bars_rx(&self) -> watch::Receiver<BarStatesMap> {
        self.bars.1.clone()
    }

    /// A sender that replaces the size of every configured surface.
    #[must_use]
    pub fn surface_sizes_tx(&self) -> watch::Sender<SurfaceSizesMap> {
        self.surface_sizes.0.clone()
    }

    /// A receiver that follows the size of every configured surface.
    #[must_use]
    pub fn surface_sizes_rx(&self) -> watch::Receiver<SurfaceSizesMap> {
        self.surface_sizes.1.clone()
    }
}
