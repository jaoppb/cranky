//! The failed script calls the event loop counts, by kind, in the entry of its context: a failure
//! moves the count of its kind by one, and a call that ran moves none.
use super::fixture::{hub_with_dp1, wired_event_loop};
use crate::domain::stats::ScriptErrorKind;
use crate::test_support::RecordingModulePort;
use cranky_events::core::SurfaceLifecycleEvent;
use cranky_events::signals::SignalKind;
use cranky_primitives::MonitorId;
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};
use std::collections::HashMap;

fn port() -> RecordingModulePort {
    let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
    RecordingModulePort::new(rect, vec![SignalKind::Time])
}

#[test]
fn a_failed_refresh_counts_one_refresh_error_each_time() {
    let (mut event_loop, _wiring) = wired_event_loop(port().failing_refreshes(), hub_with_dp1(1.0));
    event_loop.refresh_port(&[SignalKind::Time]);
    event_loop.refresh_port(&[SignalKind::Time]);
    assert_eq!(
        event_loop.ctx.stats().script_errors(),
        [(ScriptErrorKind::Refresh, 2)]
    );
}

#[test]
fn a_failed_render_counts_one_render_error_per_pass() {
    let (mut event_loop, _wiring) = wired_event_loop(port().failing_renders(), hub_with_dp1(1.0));
    event_loop.render_all_monitors(&mut HashMap::<MonitorId, TaffyLayoutAdapter>::new());
    assert_eq!(
        event_loop.ctx.stats().script_errors(),
        [(ScriptErrorKind::Render, 1)]
    );
}

#[test]
fn a_failed_callback_counts_one_callback_error() {
    let (mut event_loop, _wiring) =
        wired_event_loop(port().failing_calls("boom"), hub_with_dp1(1.0));
    let dismissed = SurfaceLifecycleEvent::PopupDismissed;
    event_loop.handle_lifecycle_event(&MonitorId::new("DP-1"), dismissed);
    assert_eq!(
        event_loop.ctx.stats().script_errors(),
        [(ScriptErrorKind::Callback, 1)]
    );
}

#[test]
fn calls_that_ran_count_no_error() {
    let (mut event_loop, _wiring) = wired_event_loop(port(), hub_with_dp1(1.0));
    event_loop.refresh_port(&[SignalKind::Time]);
    event_loop.render_all_monitors(&mut HashMap::<MonitorId, TaffyLayoutAdapter>::new());
    event_loop.handle_lifecycle_event(
        &MonitorId::new("DP-1"),
        SurfaceLifecycleEvent::PopupDismissed,
    );
    assert_eq!(event_loop.ctx.stats().script_errors().len(), 0);
}

#[test]
fn a_refresh_or_a_callback_that_failed_leaves_no_stage_behind() {
    let (mut event_loop, _wiring) = wired_event_loop(
        port().failing_refreshes().failing_calls("boom"),
        hub_with_dp1(1.0),
    );
    event_loop.refresh_port(&[SignalKind::Time]);
    event_loop.handle_lifecycle_event(
        &MonitorId::new("DP-1"),
        SurfaceLifecycleEvent::PopupDismissed,
    );
    assert!(event_loop.ctx.stats().in_stage().is_none());
}
