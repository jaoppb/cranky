//! How a picture named by `src` reaches the layout, and what makes a render with an equal tree
//! new again: a load that ended, or a failure old enough to be tried again.
use super::pipeline::RenderPipeline;
use crate::test_support::{
    MockLayoutEngine, MockVdomDiff, PipelineFixture, TestModulePort, process_monitor,
};
use cranky_canvas::ports::text::TextMeasurer;
use cranky_images::domain::picture::{Lookup, Picture, Status};
use cranky_images::domain::source::ImageSrc;
use cranky_primitives::geometry::Size;
use cranky_primitives::{BinaryData, MonitorId};
use cranky_render::layout_engine::domain::{LayoutError, LayoutRoot, RenderNode, StyledNode};
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::vdom::domain::{ElementSelectors, ImageContent, VNode, VNodeKind};
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    /// The pixels of the image each layout of this thread was given.
    static LAID_OUT: RefCell<Vec<(Vec<u8>, Size)>> = const { RefCell::new(Vec::new()) };
}

/// A layout engine that lays everything out as `MockLayoutEngine` does and notes the image it
/// was given.
#[derive(Default)]
struct RecordingEngine(MockLayoutEngine);

impl LayoutEnginePort for RecordingEngine {
    fn calculate_layout(
        &mut self,
        root: LayoutRoot,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<RenderNode, LayoutError> {
        if let StyledNode::Image {
            data, pixel_size, ..
        } = root.node()
        {
            LAID_OUT.with_borrow_mut(|seen| seen.push((data.as_slice().to_vec(), *pixel_size)));
        }
        self.0.calculate_layout(root, measurer)
    }
}

fn laid_out() -> Vec<(Vec<u8>, Size)> {
    LAID_OUT.with_borrow(Clone::clone)
}

fn src() -> ImageSrc {
    ImageSrc::new("/cover.png")
}

fn image_port() -> TestModulePort {
    TestModulePort::new(VNode::new_image(
        ImageContent::from_src(src()),
        ElementSelectors::default(),
        None,
    ))
}

fn ready() -> Lookup {
    let data = BinaryData::new(vec![1, 2, 3, 4]);
    Lookup::Ready(Arc::new(Picture::new(data, Size::new(1, 1))))
}

/// A pending source lays out empty and is recorded as pending; nothing changing leaves the next
/// diff empty.
#[test]
fn a_pending_picture_lays_out_empty_and_is_waited_for() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<RecordingEngine>::default();
    let mon = MonitorId::new("DP-1");
    let port = image_port();
    fixture.images().set(&src(), Lookup::Pending);

    assert!(process_monitor(&mut pipeline, &port, fixture.ctx(&mon)).is_some());

    assert_eq!(laid_out(), vec![(Vec::new(), Size::new(0, 0))]);
    assert!(pipeline.waits_for_images());
    assert_eq!(
        pipeline.image_uses().get(&mon),
        Some(&vec![(src(), Status::Pending)])
    );
    let again = pipeline.diff(&port, fixture.ctx(&mon).diff_input(&MockVdomDiff));
    assert!(again.is_none());
}

/// A load that ended makes an equal tree new again, and the layout gets the picture's pixels
/// while the stored tree keeps the source.
#[test]
fn a_picture_that_loaded_dirties_an_equal_tree_and_is_laid_out() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<RecordingEngine>::default();
    let mon = MonitorId::new("DP-1");
    let port = image_port();
    fixture.images().set(&src(), Lookup::Pending);
    assert!(process_monitor(&mut pipeline, &port, fixture.ctx(&mon)).is_some());

    fixture.images().set(&src(), ready());
    let diff = pipeline
        .diff(&port, fixture.ctx(&mon).diff_input(&MockVdomDiff))
        .expect("the picture is ready now");
    assert!(diff.vdom_dirty());
    assert!(pipeline.layout_and_paint(diff, fixture.ctx(&mon)).is_some());

    let last = laid_out().pop();
    assert_eq!(last, Some((vec![1, 2, 3, 4], Size::new(1, 1))));
    assert!(!pipeline.waits_for_images());
    let stored = pipeline.vdom_trees().get(&mon).expect("a stored tree");
    let VNodeKind::Image {
        data, src: kept, ..
    } = stored.kind()
    else {
        panic!("not an image");
    };
    assert_eq!((data.len(), kept), (0, &Some(src())));
}

/// A failure that becomes absent again (its 60 s passed) is retried by the next render.
#[test]
fn a_failure_that_expired_is_retried() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<RecordingEngine>::default();
    let mon = MonitorId::new("DP-1");
    let port = image_port();
    fixture.images().set(&src(), Lookup::Failed);
    assert!(process_monitor(&mut pipeline, &port, fixture.ctx(&mon)).is_some());
    assert!(!pipeline.waits_for_images());
    let quiet = pipeline.diff(&port, fixture.ctx(&mon).diff_input(&MockVdomDiff));
    assert!(quiet.is_none());

    fixture.images().forget(&src());
    let diff = pipeline
        .diff(&port, fixture.ctx(&mon).diff_input(&MockVdomDiff))
        .expect("the failure expired");
    assert!(diff.vdom_dirty());
}

/// Every source of the tree, a fallback's and a closed popup's too, is held until the tree no
/// longer names it or its monitor goes.
#[test]
fn the_sources_of_the_latest_tree_are_held() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<RecordingEngine>::default();
    let mon = MonitorId::new("DP-1");
    let image = |name: &str| {
        VNode::new_image(
            ImageContent::from_src(ImageSrc::new(name)),
            ElementSelectors::default(),
            None,
        )
    };
    let tooltip = image("/a.png").with_tooltip(Box::new(image("/b.png")));
    let port = TestModulePort::new(tooltip);
    assert!(process_monitor(&mut pipeline, &port, fixture.ctx(&mon)).is_some());
    assert_eq!(fixture.images().held(), ["/a.png", "/b.png"]);

    let next = TestModulePort::new(image("/c.png"));
    assert!(process_monitor(&mut pipeline, &next, fixture.ctx(&mon)).is_some());
    assert_eq!(fixture.images().held(), ["/c.png"]);

    pipeline.retain_monitors(&std::collections::HashSet::new());
    assert_eq!(fixture.images().held(), [""; 0]);
}

/// A tree that names no source records no use and waits for nothing.
#[test]
fn a_tree_without_sources_records_no_images() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<RecordingEngine>::default();
    let mon = MonitorId::new("DP-1");
    let port = TestModulePort::new(VNode::new_image(
        ImageContent::new(vec![9, 9, 9, 9], Size::new(1, 1)),
        ElementSelectors::default(),
        None,
    ));
    assert!(process_monitor(&mut pipeline, &port, fixture.ctx(&mon)).is_some());
    assert!(pipeline.image_uses().is_empty());
    assert!(!pipeline.waits_for_images());
}

/// A monitor that is gone drops its recorded uses.
#[test]
fn a_gone_monitor_drops_its_image_uses() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<RecordingEngine>::default();
    let mon = MonitorId::new("DP-1");
    fixture.images().set(&src(), Lookup::Pending);
    assert!(process_monitor(&mut pipeline, &image_port(), fixture.ctx(&mon)).is_some());
    pipeline.retain_monitors(&std::collections::HashSet::new());
    assert!(pipeline.image_uses().is_empty());
}
