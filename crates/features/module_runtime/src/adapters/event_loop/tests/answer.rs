//! The app's "render and answer" request: what is ready is applied, the module renders and the
//! answer follows the size reports on the same queue.
use super::fixture::{ChannelEventLoop, MODULE, Wiring, empty_hub, hub_with_dp1, wired_event_loop};
use super::run_harness::{SUBS, clickable, settle};
use crate::adapters::event_loop::answer::FromApp;
use crate::adapters::event_loop::runner::{EventLoopEvent, RenderRequest};
use crate::ports::LayoutEvent;
use crate::test_support::{PortLog, RecordingModulePort};
use cranky_events::signals::SignalKind;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{ChildBounds, MonitorId, SizeConstraint};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use futures_util::stream::{SelectAll, StreamExt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Parts = (ChannelEventLoop, Wiring, Arc<Mutex<PortLog>>);

fn unstarted(hub: Arc<cranky_events::signals::SignalHub>) -> Parts {
    let port = RecordingModulePort::new(clickable(), SUBS.to_vec());
    let log = port.log();
    let (event_loop, wiring) = wired_event_loop(port, hub);
    (event_loop, wiring, log)
}

fn answer(event_loop: &mut ChannelEventLoop, signals: Vec<SignalKind>) {
    let mut engines: HashMap<MonitorId, TaffyLayoutAdapter> = HashMap::new();
    let request = RenderRequest { number: 4, signals };
    event_loop.answer(&mut engines, (&request, &SUBS));
}

const ANSWER: LayoutEvent = LayoutEvent::Rendered {
    module_id: MODULE,
    number: 4,
};

/// The signal that was ready is applied before the render, whose size report goes out before the
/// answer.
#[test]
fn the_size_report_is_sent_before_the_answer() {
    let (mut event_loop, wiring, log) = unstarted(hub_with_dp1(1.0));

    answer(&mut event_loop, vec![SignalKind::Time]);

    let sent: Vec<LayoutEvent> = wiring.sent.layout_events.try_iter().collect();
    assert!(
        matches!(sent.first(), Some(LayoutEvent::ModuleSizeChanged { .. })),
        "{sent:?}"
    );
    assert_eq!(sent.get(1..), Some(&[ANSWER][..]));
    let log = log.lock().unwrap();
    assert_eq!(log.refreshes(), vec![vec![SignalKind::Time]]);
    assert_eq!(log.renders(), 1);
}

/// With no signal ready, new bounds that are waiting refresh the script before it renders.
#[test]
fn waiting_bounds_are_applied_before_the_answer() {
    let (mut event_loop, wiring, log) = unstarted(hub_with_dp1(1.0));
    let rect = Rect::new(Position::new(0, 0), Size::new(10, 10));
    let bounds = ChildBounds::new(rect, SizeConstraint::none());
    let sent = HashMap::from([(MonitorId::new("DP-1"), bounds)]);
    wiring.layouts.send(sent).unwrap();

    answer(&mut event_loop, Vec::new());

    assert_eq!(log.lock().unwrap().refreshes(), vec![SUBS.to_vec()]);
}

/// A module with nothing to render still answers.
#[test]
fn a_module_with_no_monitor_answers() {
    let (mut event_loop, wiring, _log) = unstarted(empty_hub());

    answer(&mut event_loop, Vec::new());

    let sent: Vec<LayoutEvent> = wiring.sent.layout_events.try_iter().collect();
    assert_eq!(sent, vec![ANSWER]);
}

/// A request takes with it the signals that are ready.
#[test]
fn a_request_carries_the_ready_signals() {
    cranky_test_utils::block_on(async {
        let mut ready = SelectAll::new();
        ready.push(futures_util::stream::iter([SignalKind::Time]).boxed());

        let event = FromApp::Request(9).into_event(&mut ready);

        let request = RenderRequest {
            number: 9,
            signals: vec![SignalKind::Time],
        };
        assert_eq!(event, EventLoopEvent::RenderRequested(request));
    });
}

/// Of two requests the module has not read, it answers the newest alone.
#[test]
fn only_the_newest_request_is_answered() {
    cranky_test_utils::block_on(async {
        let (mut event_loop, wiring, _log) = unstarted(empty_hub());
        let (requests, asked) = tokio::sync::watch::channel(0);
        event_loop.ctx = event_loop.ctx.with_requests(asked);
        let task = tokio::spawn(event_loop.run());
        settle().await;

        requests.send(1).unwrap();
        requests.send(2).unwrap();
        settle().await;

        let answers: Vec<LayoutEvent> = wiring.sent.layout_events.try_iter().collect();
        let newest = LayoutEvent::Rendered {
            module_id: MODULE,
            number: 2,
        };
        assert_eq!(answers, vec![newest]);
        task.abort();
    });
}
