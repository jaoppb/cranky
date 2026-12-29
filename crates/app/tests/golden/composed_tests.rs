//! The composed trees and images, and where the embedded modules land.

use crate::case::Orientation;
use crate::composed::{self, Composition, Zoom};
use crate::render::Look;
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
        (Orientation::Horizontal, Size::new(1920, 42)),
        (Orientation::Vertical, Size::new(42, 1920)),
    ] {
        let found = composed::bar(&painter, orientation, Zoom::One).expect("composed");
        assert_eq!(*found.tree().rect().size(), size);
        assert_eq!(
            names(&found),
            ["workspace", "clock", "metrics", "notifications", "systray"]
        );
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

    assert_eq!((found.image().width(), found.image().height()), (3840, 84));
    assert_eq!(*found.tree().rect().size(), Size::new(1920, 42));
}

#[test]
fn the_composed_panel_draws_every_section() {
    let found = composed::quick_actions(&painter()).expect("composed");

    assert_eq!(
        names(&found),
        [
            "calendar",
            "mpris_card",
            "metrics_card",
            "notifications_list"
        ]
    );
    assert_eq!(found.image().width(), 360);
    assert_placed(&found);
}

/// The bar is 40px thick, and the focus rule lies outside it, so its content has all 40px.
#[test]
fn a_built_in_module_is_as_thick_as_the_bar_and_a_user_one_keeps_its_size_centred() {
    const SLOTS: &str =
        "[surface.main.options]\nleft = [\"clock\"]\ncenter = []\nright = [\"mine\"]";
    let painter = painter();
    for (orientation, filled, kept) in [
        (Orientation::Horizontal, (0, 40), (13, 14)),
        (Orientation::Vertical, (0, 40), (10, 20)),
    ] {
        let found = composed::slot_bounds(&painter, orientation, (SLOTS, Size::new(20, 14), None))
            .expect("composed");
        let across: Vec<(i32, u32)> = found
            .iter()
            .map(|layout| {
                let rect = layout.bounds().rect();
                match orientation {
                    Orientation::Horizontal => (rect.y(), rect.height()),
                    Orientation::Vertical => (rect.x(), rect.width()),
                }
            })
            .collect();
        assert_eq!(across, [filled, kept], "{orientation:?}");
    }
}

/// The line `docs/bars.md` gives for a script of one's own under a built-in name.
#[test]
fn a_height_of_auto_in_ones_own_bar_sheet_gives_a_module_its_own_size_back() {
    const SLOTS: &str = "[surface.main.options]\nleft = [\"clock\"]\ncenter = []\nright = []";
    let sheet = format!(
        "{}\nmodule.clock:horizontal {{ height: auto; }}\n",
        include_str!("../../../../assets/styles/bar.css")
    );
    let found = composed::slot_bounds(
        &painter(),
        Orientation::Horizontal,
        (SLOTS, Size::new(20, 14), Some(&sheet)),
    )
    .expect("composed");

    let across: Vec<(i32, u32)> = found
        .iter()
        .map(|layout| layout.bounds().rect())
        .map(|rect| (rect.y(), rect.height()))
        .collect();
    assert_eq!(across, [(13, 14)]);
}

/// The focused monitor's mark takes no room from the bar: every box is where it is without it.
#[test]
fn nothing_in_the_bar_moves_or_changes_size_with_the_focus() {
    let painter = painter();
    for orientation in Orientation::BOTH {
        let boxes = |look| composed::bar_boxes(&painter, orientation, &look).expect("laid out");
        let focused = boxes(Look::at_rest());

        assert!(focused.len() > 5, "{orientation:?}: {focused:?}");
        assert_eq!(focused, boxes(Look::unfocused()), "{orientation:?}");
    }
}
