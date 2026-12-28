//! What the run loop does with the interactions it polls: the script calls, refreshes and renders
//! each one leads to.
use super::fixture::MODULE;
use super::run_harness::{SUBS, click, clickable, settle, start};
use crate::test_support::{PortLog, RecordingModulePort};
use cranky_events::core::{
    InteractionEvent, PointerButton, PointerEvent, SurfaceKind, SurfaceLifecycleEvent,
};
use cranky_events::signals::SignalKind;
use cranky_primitives::FunctionName;
use cranky_primitives::geometry::Position;
use cranky_render::styling::domain::Orientation;
use cranky_render::vdom::domain::{
    ElementSelectors, Interactions, ProgressBar, SliderParams, SliderSpec, UiAction, VNode,
};
use std::time::Duration;

/// The signals each refresh carried and how many trees were rendered, as `log` recorded them.
fn refreshes_and_renders(log: &PortLog) -> (Vec<Vec<SignalKind>>, usize) {
    (log.refreshes().to_vec(), log.renders())
}

/// A click calls the script on its monitor, then refreshes with the subscriptions and renders.
#[test]
fn a_click_calls_the_script_then_refreshes_and_renders() {
    cranky_test_utils::block_on(async {
        let running = start(RecordingModulePort::new(clickable(), SUBS.to_vec())).await;
        running.take();
        running.interact(MODULE, click());
        settle().await;
        let log = running.take();
        let toggle = (
            "toggle".to_string(),
            vec!["event=click,monitor=DP-1".to_string()],
        );
        assert_eq!(log.calls(), vec![toggle]);
        assert_eq!(refreshes_and_renders(&log), (vec![SUBS.to_vec()], 1));
    });
}

/// A failed call changes nothing a click would render, so there is neither refresh nor render.
#[test]
fn a_click_whose_call_fails_neither_refreshes_nor_renders() {
    cranky_test_utils::block_on(async {
        let port = RecordingModulePort::new(clickable(), SUBS.to_vec()).failing_calls("boom");
        let running = start(port).await;
        running.take();
        running.interact(MODULE, click());
        settle().await;
        let log = running.take();
        assert_eq!(log.calls().len(), 1);
        assert_eq!(refreshes_and_renders(&log), (vec![], 0));
    });
}

/// A press changes the pointer state only: a render, no call and no refresh. A dismissed popup
/// calls its handler, refreshes and renders.
#[test]
fn a_press_renders_and_a_dismissed_popup_calls_its_handler_and_renders() {
    cranky_test_utils::block_on(async {
        let running = start(RecordingModulePort::new(clickable(), SUBS.to_vec())).await;
        running.take();
        let press = PointerEvent::ButtonPress {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(5, 5),
        };
        running.interact(MODULE, InteractionEvent::Pointer(press));
        settle().await;
        let log = running.take();
        assert_eq!(
            (log.calls().to_vec(), refreshes_and_renders(&log)),
            (vec![], (vec![], 1))
        );

        let dismissed = InteractionEvent::Lifecycle(SurfaceLifecycleEvent::PopupDismissed);
        running.interact(MODULE, dismissed);
        settle().await;
        let log = running.take();
        let ctx = vec!["event=dismiss,monitor=DP-1".to_string()];
        assert_eq!(log.calls(), [("on_popup_dismiss".to_string(), ctx)]);
        assert_eq!(refreshes_and_renders(&log), (vec![SUBS.to_vec()], 1));
    });
}

/// The run loop wakes by itself when nothing refreshes a held slider.
#[test]
fn a_held_slider_is_let_go_after_two_seconds_without_a_refresh() {
    cranky_test_utils::block_on(async {
        let running = start(RecordingModulePort::new(slider(), vec![])).await;
        for event in [press(), release()] {
            running.interact(MODULE, InteractionEvent::Pointer(event));
            settle().await;
        }
        running.take();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(running.take().renders(), 0);
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert_eq!(running.take().renders(), 1);
    });
}

/// A bar that is a slider with a change handler.
fn slider() -> VNode {
    let (fraction, spec) = SliderSpec::from_script(SliderParams {
        value: Some(10.0),
        on_change: Some(UiAction::ScriptCall(FunctionName::new("changed").into())),
        ..SliderParams::default()
    });
    let bar = ProgressBar::new(fraction, Orientation::Horizontal).into_slider(spec);
    VNode::new_progress(bar, ElementSelectors::default(), Interactions::default())
}

fn press() -> PointerEvent {
    PointerEvent::ButtonPress {
        surface: SurfaceKind::Bar,
        button: PointerButton::Left,
        pos: Position::new(5, 4),
    }
}

fn release() -> PointerEvent {
    PointerEvent::ButtonRelease {
        surface: SurfaceKind::Bar,
        button: PointerButton::Left,
        pos: Position::new(5, 4),
    }
}
