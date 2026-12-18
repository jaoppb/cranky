//! The image store's `settled` counter in the run loop: who it wakes, and who it leaves alone.
use super::run_harness::{clickable, settle, start, start_with_images};
use crate::test_support::{FakeImageStore, RecordingModulePort};
use cranky_images::domain::picture::{Lookup, Picture};
use cranky_images::domain::source::ImageSrc;
use cranky_primitives::BinaryData;
use cranky_primitives::geometry::Size;
use cranky_render::vdom::domain::{ElementSelectors, ImageContent, VNode};
use std::sync::Arc;

fn cover() -> ImageSrc {
    ImageSrc::new("/cover.png")
}

fn cover_node() -> VNode {
    VNode::new_image(
        ImageContent::from_src(cover()),
        ElementSelectors::default(),
        None,
    )
}

/// A module that waits for a picture is rendered again when the load ends.
#[test]
fn a_load_that_ends_renders_a_module_that_waits_for_the_picture() {
    cranky_test_utils::block_on(async {
        let images = Arc::new(FakeImageStore::default());
        let port = RecordingModulePort::new(cover_node(), Vec::new());
        let running = start_with_images(port, images.clone()).await;
        running.take();

        let data = BinaryData::new(vec![1, 2, 3, 4]);
        images.set(
            &cover(),
            Lookup::Ready(Arc::new(Picture::new(data, Size::new(1, 1)))),
        );
        settle().await;

        assert_eq!(running.take().renders(), 1);
    });
}

/// A module whose last render used no picture ignores a load that ends.
#[test]
fn a_load_that_ends_leaves_a_module_that_waits_for_nothing_alone() {
    cranky_test_utils::block_on(async {
        let images = Arc::new(FakeImageStore::default());
        let port = RecordingModulePort::new(clickable(), Vec::new());
        let running = start_with_images(port, images.clone()).await;
        running.take();

        images.set(&cover(), Lookup::Failed);
        settle().await;

        assert_eq!(running.take().renders(), 0);
    });
}

/// A module that was given no store keeps running: its closed-never watch is not a shutdown.
#[test]
fn a_module_without_an_image_store_keeps_running() {
    cranky_test_utils::block_on(async {
        let running = start(RecordingModulePort::new(clickable(), Vec::new())).await;
        settle().await;
        assert!(!running.task.is_finished());
    });
}
