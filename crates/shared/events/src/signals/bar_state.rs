//! The runtime state of each placed bar, which outlives every surface and module of that bar.

use cranky_config::domain::Visibility;
use cranky_primitives::{BarName, MonitorId};
use std::collections::HashMap;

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

/// The state of every placed bar, one entry per bar and output it is placed on.
pub type BarStatesMap = HashMap<BarSite, BarState>;
