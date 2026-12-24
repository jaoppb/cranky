//! The composed trees and images, and where the embedded modules land.

use crate::case::Orientation;
use crate::composed::{self, Composition, Zoom};
use crate::render::Painter;
use cranky_primitives::geometry::Size;

fn painter() -> Painter {
    Painter::new().expect("the pinned font")
}

fn names(found: &Composition) -> Vec<&str> {
    found
        .children()
        .iter()
        .map(|child| child.layout().key().name().as_str())
        .collect()
}

/// Every child has its own size and lies inside its parent.
fn assert_placed(found: &Composition) {
    let parent = found.tree().rect();
    for child in found.children() {
        let rect = child.layout().bounds().rect();
        assert!(rect.width() > 0 && rect.height() > 0, "{rect:?}");
        assert_eq!(child.tree().rect().size(), rect.size());
        let right = i64::from(rect.x()).saturating_add(rect.width().into());
        let bottom = i64::from(rect.y()).saturating_add(rect.height().into());
        assert!(
            rect.x() >= 0 && right <= i64::from(parent.width()),
            "{rect:?}"
        );
        assert!(
            rect.y() >= 0 && bottom <= i64::from(parent.height()),
            "{rect:?}"
        );
    }
}

#[test]
fn the_composed_bar_places_the_modules_of_the_default_slots_along_the_whole_edge() {
    let painter = painter();
    for (orientation, size) in [
        (Orientation::Horizontal, Size::new(1920, 40)),
        (Orientation::Vertical, Size::new(40, 1920)),
    ] {
        let found = composed::bar(&painter, orientation, Zoom::One).expect("composed");
        assert_eq!(*found.tree().rect().size(), size);
        assert_eq!(names(&found), ["workspace", "clock", "metrics", "systray"]);
        assert_eq!(
            (found.image().width(), found.image().height()),
            (size.width(), size.height())
        );
        assert_placed(&found);
    }
}

#[test]
fn a_scale_of_two_doubles_the_image_and_not_the_layout() {
    let found = composed::bar(&painter(), Orientation::Horizontal, Zoom::Two).expect("composed");

    assert_eq!((found.image().width(), found.image().height()), (3840, 80));
    assert_eq!(*found.tree().rect().size(), Size::new(1920, 40));
}

#[test]
fn the_composed_panel_draws_every_section() {
    let found = composed::quick_actions(&painter()).expect("composed");

    assert_eq!(names(&found), ["mpris_card", "metrics_card", "calendar"]);
    assert_eq!(found.image().width(), 360);
    assert_placed(&found);
}
