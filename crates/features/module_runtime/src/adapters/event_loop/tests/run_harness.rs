//! A run loop spawned on a current-thread runtime, with the log of its port, for the tests that
//! drive it through the hub.
use super::fixture::{Wiring, hub_with_dp1, plain_services, wired_event_loop};
use crate::test_support::{FakeImageStore, PortLog, RecordingModulePort};
use cranky_events::core::{InteractionEvent, PointerButton, PointerEvent, SurfaceKind};
use cranky_events::signals::SignalKind;
use cranky_primitives::geometry::Position;
use cranky_primitives::{FunctionName, ModuleId, MonitorId};
use cranky_render::vdom::domain::{
    ClickHandlers, ElementSelectors, Interactions, TextContent, UiAction, VNode,
};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

pub(super) const SUBS: [SignalKind; 2] = [SignalKind::Time, SignalKind::Hyprland];

/// A 10x10 bar text that calls `toggle` when clicked.
pub(super) fn clickable() -> VNode {
    let toggle =
        ClickHandlers::from_single(UiAction::ScriptCall(FunctionName::new("toggle").into()));
    VNode::new_text(
        TextContent::new("bar".to_string()),
        ElementSelectors::default(),
        Interactions::new(Some(toggle), None, None),
    )
}

/// A run loop spawned for `MODULE`, with the log of its port.
pub(super) struct Running {
    pub(super) wiring: Wiring,
    log: Arc<Mutex<PortLog>>,
    pub(super) task: JoinHandle<()>,
}

impl Running {
    /// What the port was asked to do since the last call.
    pub(super) fn take(&self) -> PortLog {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    /// Sends `event` on DP-1 to `module` through the hub's pointer channel.
    pub(super) fn interact(&self, module: ModuleId, event: InteractionEvent) {
        self.wiring
            .hub
            .pointer_router()
            .send(module, (MonitorId::new("DP-1"), event));
    }
}

/// Lets the spawned run loop handle everything sent so far.
pub(super) async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

/// Spawns the run loop of `port` on a hub with DP-1, and lets it start.
pub(super) async fn start(port: RecordingModulePort) -> Running {
    let log = port.log();
    let (event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    let task = tokio::spawn(event_loop.run());
    settle().await;
    Running { wiring, log, task }
}

/// Spawns the run loop of `port` with `images` as its image store, and lets it start.
pub(super) async fn start_with_images(
    port: RecordingModulePort,
    images: Arc<FakeImageStore>,
) -> Running {
    let log = port.log();
    let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    event_loop.services = plain_services().with_images(images);
    let task = tokio::spawn(event_loop.run());
    settle().await;
    Running { wiring, log, task }
}

/// A pointer motion to (5, 5) on the bar.
pub(super) fn motion() -> InteractionEvent {
    InteractionEvent::Pointer(PointerEvent::PointerMotion {
        surface: SurfaceKind::Bar,
        pos: Position::new(5, 5),
    })
}

/// A left click at (5, 5) on the bar.
pub(super) fn click() -> InteractionEvent {
    InteractionEvent::Pointer(PointerEvent::Click {
        surface: SurfaceKind::Bar,
        button: PointerButton::Left,
        pos: Position::new(5, 5),
    })
}

/// Each refresh's signals, in any order.
pub(super) fn kinds(refreshes: &[Vec<SignalKind>]) -> Vec<HashSet<SignalKind>> {
    refreshes
        .iter()
        .map(|signals| signals.iter().copied().collect())
        .collect()
}
