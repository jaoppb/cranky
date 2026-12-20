//! The stats of floating content, painted by the event loop after the pass that laid it out.
use super::lifecycle::{create_test_event_loop_and_channel, outcome_with, popup_text};
use crate::domain::{PopupRenderLayout, Segment};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::{Position, Rect, Size};
use std::sync::Arc;

fn popup() -> PopupRenderLayout {
    let anchor = Rect::new(Position::new(0, 0), Size::new(50, 20));
    PopupRenderLayout::new(anchor, popup_text(Size::new(30, 12)), None)
}

/// The event loop's pipeline counts into the entry its context holds, which is the one a table
/// reader sees.
#[test]
fn the_pipeline_counts_into_the_entry_of_the_context() {
    let (event_loop, _id, _display) = create_test_event_loop_and_channel();
    assert!(Arc::ptr_eq(
        event_loop.render_pipeline.stats(),
        event_loop.ctx.stats()
    ));
}

/// Showing a popup paints it once: one sample of `paint` and `paint.floating`, and no render of its
/// own. The same popup dispatched again paints nothing, so records nothing.
#[test]
fn showing_a_popup_counts_one_floating_paint_and_dispatching_it_again_none() {
    let (mut event_loop, _id, _display) = create_test_event_loop_and_channel();
    let monitor = MonitorId::new("DP-1");
    event_loop.dispatch_render_outcome(&monitor, &outcome_with(Some(popup())));

    let row = event_loop.ctx.stats().snapshot().remove(&monitor).unwrap();
    assert_eq!((row.renders(), row.skipped()), (0, 0));
    for segment in Segment::ALL {
        let expected = u64::from(matches!(segment, Segment::Paint | Segment::PaintFloating));
        assert_eq!(row.segment(segment).count(), expected, "{}", segment.name());
    }

    event_loop.dispatch_render_outcome(&monitor, &outcome_with(Some(popup())));
    let again = event_loop.ctx.stats().snapshot().remove(&monitor).unwrap();
    assert_eq!(again.segment(Segment::PaintFloating).count(), 1);
}
