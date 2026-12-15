//! What dispatching one render outcome sends to the surface manager: the buffer, under the
//! module's embedding site.
use super::fixture::{ChannelEventLoop, PARENT, Wiring, embed, empty_hub, wired_event_loop};
use super::lifecycle::make_test_rect_node;
use crate::domain::render_pipeline::{EmbedReport, PipelineLayout};
use crate::domain::render_pipeline::{FloatingLayouts, RenderOutcome};
use crate::ports::SurfaceParent;
use crate::test_support::TestModulePort;
use cranky_primitives::geometry::{Position, Scale, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{LayoutSurface, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{FloatingKind, PopupTarget};
use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};

/// An event loop for module 42 rendering a plain rect, on a hub with no monitor.
pub(super) fn plain_event_loop() -> (ChannelEventLoop, Wiring) {
    let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
    wired_event_loop(TestModulePort::new(rect), empty_hub())
}

/// An outcome at scale 1 with nothing open, painted into `buffer` at `position` if any.
fn painted(buffer: Option<(RenderBuffer, Position)>) -> RenderOutcome {
    RenderOutcome::new(
        PipelineLayout::new(
            make_test_rect_node(),
            FloatingLayouts::default(),
            EmbedReport::new(None, vec![]),
        ),
        buffer,
        Scale::new(1.0),
    )
}

#[test]
fn an_embedded_module_submits_its_buffer_under_its_site() {
    let monitor = MonitorId::new("HDMI-A-1");
    let (event_loop, wiring) = plain_event_loop();
    let mut event_loop = embed(event_loop, LayoutSurface::Panel);
    let buffer = RenderBuffer::new(vec![0u8; 6 * 4 * 4], Size::new(6, 4));

    event_loop.dispatch_render_outcome(
        &monitor,
        &painted(Some((buffer.clone(), Position::new(5, 3)))),
    );

    let frames = wiring.surfaces.take_frames();
    let [(frame, parent)] = frames.as_slice() else {
        panic!("expected one frame, got {}", frames.len());
    };
    assert_eq!(frame.module_id(), ModuleId::new(42));
    assert_eq!(frame.monitor_id(), &monitor);
    assert_eq!(frame.position(), Position::new(5, 3));
    assert_eq!(frame.buffer(), &buffer);
    let site = FloatingKind::Panel(PopupTarget::new(PARENT, monitor));
    assert_eq!(parent, &Some(SurfaceParent::Floating(site)));
}

#[test]
fn a_top_level_module_submits_its_buffer_with_no_parent_and_nothing_without_one() {
    let (mut event_loop, wiring) = plain_event_loop();
    let buffer = RenderBuffer::new(vec![0u8; 2 * 3 * 4], Size::new(2, 3));
    let monitor = MonitorId::new("DP-2");

    event_loop.dispatch_render_outcome(&monitor, &painted(None));
    assert_eq!(wiring.surfaces.frame_count(), 0);

    event_loop.dispatch_render_outcome(&monitor, &painted(Some((buffer, Position::new(0, 0)))));
    let frames = wiring.surfaces.take_frames();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].0.module_id(), ModuleId::new(42));
    assert_eq!(frames[0].1, None);
}

/// `event_loop` as a module of `bar`.
fn in_bar(mut event_loop: ChannelEventLoop, bar: &str) -> ChannelEventLoop {
    let bar = cranky_primitives::BarName::new(bar).expect("a valid bar name");
    event_loop.ctx = event_loop.ctx.with_bar(bar);
    event_loop
}

#[test]
fn a_frame_and_its_parent_site_name_the_bar_of_the_module() {
    let monitor = MonitorId::new("DP-1");
    let (event_loop, wiring) = plain_event_loop();
    let mut event_loop = in_bar(embed(event_loop, LayoutSurface::Popup), "side");
    let buffer = RenderBuffer::new(vec![0u8; 4], Size::new(1, 1));

    event_loop.dispatch_render_outcome(&monitor, &painted(Some((buffer, Position::new(0, 0)))));

    let frames = wiring.surfaces.take_frames();
    let [(frame, parent)] = frames.as_slice() else {
        panic!("expected one frame, got {}", frames.len());
    };
    let side = cranky_primitives::BarName::new("side").expect("a valid bar name");
    assert_eq!(frame.bar(), &side);
    let embedder = FloatingKind::Popup(PopupTarget::new(PARENT, monitor).with_bar(side));
    assert_eq!(parent, &Some(SurfaceParent::Floating(embedder)));
}

#[test]
fn a_popup_opened_by_a_module_is_owned_by_its_bar() {
    use cranky_render::layout_engine::domain::DisplayCommand;
    let monitor = MonitorId::new("DP-1");
    let (event_loop, wiring) = plain_event_loop();
    let mut event_loop = in_bar(event_loop, "side");
    let outcome = RenderOutcome::new(
        PipelineLayout::new(
            make_test_rect_node(),
            FloatingLayouts::new(None, Some(make_test_rect_node()), None),
            EmbedReport::new(None, vec![]),
        ),
        None,
        Scale::new(1.0),
    );

    event_loop.dispatch_render_outcome(&monitor, &outcome);

    let Ok(DisplayCommand::ShowFloatingSurface(show)) = wiring.sent.display.try_recv() else {
        panic!("expected the panel to be shown");
    };
    let FloatingKind::Panel(target) = show.kind() else {
        panic!("expected a panel");
    };
    let side = cranky_primitives::BarName::new("side").expect("a valid bar name");
    assert_eq!(target.bar(), &side);
}
