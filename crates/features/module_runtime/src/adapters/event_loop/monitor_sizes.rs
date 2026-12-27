//! Follows the logical size of each monitor: a module whose script last read another size reads
//! the monitors again and renders on the monitors that changed, without a `refresh`.
use super::runner::EventLoop;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Size;
use cranky_render::layout_engine::domain::DisplayCommandSender;
use cranky_render::vdom::domain::UiCommandSender;
use std::collections::{HashMap, HashSet};

use crate::ports::LayoutEventSender;

/// The logical size of each monitor the compositor has told the size of.
pub(super) type MonitorSizes = HashMap<MonitorId, Size>;

/// Where a module must be rendered again after an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Redraw {
    Nothing,
    All,
    Monitors(HashSet<MonitorId>),
}

impl Redraw {
    /// Whether `monitor` is one to render.
    pub(super) fn covers(&self, monitor: &MonitorId) -> bool {
        match self {
            Self::Nothing => false,
            Self::All => true,
            Self::Monitors(monitors) => monitors.contains(monitor),
        }
    }
}

impl From<bool> for Redraw {
    /// Every monitor when a render is due, else none.
    fn from(due: bool) -> Self {
        if due { Self::All } else { Self::Nothing }
    }
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    /// The monitor sizes as the hub has them.
    pub(super) fn monitor_sizes_now(&self) -> MonitorSizes {
        self.ctx.hub().monitor_sizes_rx().borrow().clone()
    }

    /// Has the script read the monitors again if a size differs from what it last read, and
    /// tells which monitors to render.
    pub(super) fn follow_monitor_sizes(&mut self) -> Redraw {
        let now = self.monitor_sizes_now();
        let changed: HashSet<MonitorId> = now
            .keys()
            .chain(self.monitor_sizes_read.keys())
            .filter(|monitor| now.get(monitor) != self.monitor_sizes_read.get(monitor))
            .cloned()
            .collect();
        if changed.is_empty() {
            return Redraw::Nothing;
        }
        self.port.sync_monitors(self.ctx.hub());
        self.monitor_sizes_read = now;
        Redraw::Monitors(changed)
    }
}
