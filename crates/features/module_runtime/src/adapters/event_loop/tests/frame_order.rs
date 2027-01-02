//! What a module sends first when its measure changes: the display side must hold the frame
//! before the app resizes the surface for the size report.
use super::fixture::{MODULE, empty_hub, plain_services};
use super::lifecycle::make_test_rect_node;
use crate::adapters::event_loop::runner::EventLoop;
use crate::application::ModuleContext;
use crate::domain::render_pipeline::{
    EmbedReport, FloatingLayouts, PipelineLayout, RenderOutcome, SizeChange,
};
use crate::ports::{LayoutEvent, ModuleHandles, ModuleSenders, SurfaceManagerPort};
use crate::test_support::{ChannelLayoutSender, MockDisplaySender, MockUiSender, TestModulePort};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::{Position, Scale, Size};
use cranky_primitives::render::{Measure, ModuleFrame, RenderBuffer};
use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::watch;

/// For every frame submitted, its mark and the layout events that had already been sent.
struct OrderedSurfaces {
    layout_events: Mutex<Receiver<LayoutEvent>>,
    frames: Mutex<Vec<(Measure, Vec<LayoutEvent>)>>,
}

impl SurfaceManagerPort for OrderedSurfaces {
    fn submit_buffer(&self, frame: ModuleFrame) {
        let events = self
            .layout_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .try_iter()
            .collect();
        self.frames
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((frame.measure(), events));
    }
}

/// A render that painted a buffer and measured `size_change`.
fn painted(size_change: Option<SizeChange>) -> RenderOutcome {
    let buffer = RenderBuffer::new(vec![0; 4], Size::new(1, 1));
    RenderOutcome::new(
        PipelineLayout::new(
            make_test_rect_node(),
            FloatingLayouts::default(),
            EmbedReport::new(size_change, vec![]),
        ),
        Some((buffer, Position::new(0, 0))),
        Scale::new(1.0),
    )
}

/// The frames a module submits for one render that measured `size_change`.
fn submitted(size_change: Option<SizeChange>) -> Vec<(Measure, Vec<LayoutEvent>)> {
    let (layout_tx, layout_events) = channel();
    let surfaces = Arc::new(OrderedSurfaces {
        layout_events: Mutex::new(layout_events),
        frames: Mutex::default(),
    });
    let senders = ModuleSenders::new(
        Arc::new(ChannelLayoutSender::new(layout_tx)),
        Arc::new(MockDisplaySender),
        Arc::new(MockUiSender),
    );
    let hub = empty_hub();
    let (_layouts, layout_rx) = watch::channel(HashMap::new());
    let handles = ModuleHandles::new(hub, surfaces.clone(), senders);
    let ctx = ModuleContext::new(MODULE, handles, layout_rx);
    let port = TestModulePort::new(VNode::new_rect(
        ElementSelectors::default(),
        Interactions::default(),
    ));
    let mut event_loop = EventLoop::new(Box::new(port), ctx, plain_services());
    event_loop.dispatch_render_outcome(&MonitorId::new("DP-1"), &painted(size_change));
    let mut frames = surfaces
        .frames
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    std::mem::take(&mut *frames)
}

#[test]
fn a_changed_measure_sends_the_marked_frame_before_its_size_report() {
    let change = SizeChange::new(Size::new(0, 0), Size::new(50, 20));

    let frames = submitted(Some(change));

    assert_eq!(frames, [(Measure::Changed, vec![])]);
}

#[test]
fn an_unchanged_measure_sends_an_unmarked_frame() {
    assert_eq!(submitted(None), [(Measure::Kept, vec![])]);
}
