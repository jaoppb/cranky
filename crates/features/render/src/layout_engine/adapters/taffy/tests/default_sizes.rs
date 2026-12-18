//! The content size an unstyled leaf takes when nothing measures it: a progress bar's by its
//! orientation, and an image's.
use super::super::TaffyLayoutAdapter;
use super::support::{lay_out, root_path};
use crate::layout_engine::domain::{RenderNode, StyledNode};
use crate::styling::domain::{ComputedStyle, ObjectFit, Orientation, ProgressValue};
use cranky_primitives::BinaryData;
use cranky_primitives::geometry::Size;

fn progress(orientation: Orientation) -> StyledNode {
    StyledNode::Progress {
        path: root_path(),
        node_key: None,
        value: ProgressValue::new(0.5).unwrap(),
        orientation,
        slider: None,
        style: ComputedStyle::default(),
        on_click: None,
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

fn image() -> StyledNode {
    StyledNode::Image {
        path: root_path(),
        node_key: None,
        data: BinaryData::new(vec![0; 4]),
        pixel_size: Size::new(1, 1),
        style: ComputedStyle::default(),
        tooltip: None,
        popup: None,
        panel: None,
    }
}

#[test]
fn unstyled_progress_bars_and_images_take_their_default_size() {
    let size = |node| *lay_out(&mut TaffyLayoutAdapter::new(), node).rect().size();
    assert_eq!(size(progress(Orientation::Horizontal)), Size::new(40, 8));
    assert_eq!(size(progress(Orientation::Vertical)), Size::new(8, 40));
    assert_eq!(size(image()), Size::new(24, 24));
}

#[test]
fn a_laid_out_image_carries_its_style() {
    let mut style = ComputedStyle::default();
    style.set_object_fit(ObjectFit::Cover);
    let StyledNode::Image {
        path,
        data,
        pixel_size,
        ..
    } = image()
    else {
        panic!("expected an image");
    };
    let node = StyledNode::Image {
        path,
        node_key: None,
        data,
        pixel_size,
        style,
        tooltip: None,
        popup: None,
        panel: None,
    };
    let RenderNode::Image { style, .. } = lay_out(&mut TaffyLayoutAdapter::new(), node) else {
        panic!("expected an image node");
    };
    assert_eq!(style.object_fit(), Some(ObjectFit::Cover));
}
