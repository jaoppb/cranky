//! Each invariant on a layout broken on purpose, and on the nearest layout that holds.

use crate::case::Orientation;
use crate::clipping::{Window, clipping_boxes, emptied};
use crate::composed::Zoom;
use crate::invariants::{Inspector, bar_cross, in_frame, output_fit};
use crate::render::{Look, Painter, Pass, Stage};
use crate::scene::Scene;
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_render::layout_engine::domain::RenderNode;

/// The tree of a `.root` holding `children` styled by `sheet`.
fn laid_out(children: &str, sheet: &str) -> RenderNode {
    let script = format!(
        r#"function init() end
function metadata() return {{ subscriptions = {{}}, styles = {{ "broken" }} }} end
function refresh() end
function render(monitor) return ui.flex({{ class = "root", children = {{ {children} }} }}) end"#
    );
    let scene = Scene::written(Orientation::Horizontal, ("broken", &script, sheet))
        .expect("the module loads");
    let painter = Painter::new().expect("the pinned font");
    let pass = Pass::measure(SizeConstraint::none());
    let outcome = painter
        .run(&mut Stage::new(&scene, &Look::at_rest()), pass)
        .expect("a laid-out tree");
    outcome.render_tree().clone()
}

/// What the inspector finds, at `zoom`, in the tree of `laid_out`.
fn found(children: &str, sheet: &str, zoom: Zoom) -> Vec<String> {
    let tree = laid_out(children, sheet);
    let painter = Painter::new().expect("the pinned font");
    let mut inspector = Inspector::new(&painter, zoom);
    inspector.inspect(&tree, "root");
    inspector.into_found()
}

/// The one violation of `found`, which must start with `prefix`.
fn only(found: &[String], prefix: &str) {
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found.iter().all(|line| line.starts_with(prefix)),
        "{found:?}"
    );
}

const BOX: &str = r#"ui.rect({ class = "box" })"#;

#[test]
fn a_child_wider_than_its_parent_breaks_containment() {
    let sheet = ".root { width: 20px; height: 20px; } .box { width: 30px; flex-shrink: 0; }";

    only(&found(BOX, sheet, Zoom::One), "containment: root: rect");
}

#[test]
fn a_child_over_its_parents_border_breaks_containment() {
    let held = ".root { width: 20px; height: 20px; border: 2px solid #000000; }
.box { width: 10px; height: 10px; }";
    let over = format!("{held} .box {{ margin-left: -1px; }}");

    assert_eq!(found(BOX, held, Zoom::One), [""; 0]);
    only(&found(BOX, &over, Zoom::One), "containment");
}

#[test]
fn centred_children_on_different_lines_break_alignment() {
    let two = r#"ui.rect({ class = "box" }), ui.rect({ class = "box low" })"#;
    let sheet = |margin: u8| {
        format!(
            ".root {{ align-items: center; height: 30px; }}
.box {{ width: 10px; height: 10px; }} .low {{ margin-top: {margin}px; }}"
        )
    };

    only(
        &found(two, &sheet(6), Zoom::One),
        "alignment: root: the Row",
    );
    // Margins of 2px move a centre by one logical pixel: two physical ones at scale 2.
    assert_eq!(found(two, &sheet(2), Zoom::One), [""; 0]);
    only(&found(two, &sheet(2), Zoom::Two), "alignment");
    let start = sheet(6).replace("center", "flex-start");
    assert_eq!(found(two, &start, Zoom::One), [""; 0]);
}

#[test]
fn a_centred_column_holds_its_horizontal_centres() {
    let two = r#"ui.rect({ class = "box" }), ui.rect({ class = "box aside" })"#;
    let sheet = ".root { flex-direction: column; align-items: center; width: 40px; }
.box { width: 10px; height: 10px; } .aside { margin-left: 8px; }";

    only(&found(two, sheet, Zoom::One), "alignment: root: the Column");
}

#[test]
fn a_text_wider_than_its_box_breaks_text_fit_and_a_hidden_one_does_not() {
    let text = r#"ui.text({ class = "label", text = "a long label" })"#;
    let narrow = ".label { width: 10px; }";
    let hidden = ".label { width: 10px; display: none; }";

    only(
        &found(text, narrow, Zoom::One),
        "text fit: root/text \"a long label\"",
    );
    assert_eq!(found(text, hidden, Zoom::One), [""; 0]);
}

#[test]
fn a_root_thicker_than_the_bar_breaks_containment() {
    let across = Size::new(41, 12);

    assert_eq!(bar_cross(across, Orientation::Horizontal), None);
    assert!(bar_cross(across, Orientation::Vertical).is_some());
    assert_eq!(bar_cross(Size::new(40, 40), Orientation::Vertical), None);
}

#[test]
fn a_popup_larger_than_the_output_beside_the_bar_does_not_fit() {
    let tall = Size::new(1280, 681);

    assert!(output_fit(tall, Orientation::Horizontal).is_some());
    assert!(output_fit(Size::new(1280, 680), Orientation::Horizontal).is_none());
    assert!(output_fit(Size::new(1241, 720), Orientation::Vertical).is_some());
    assert!(output_fit(Size::new(1240, 720), Orientation::Vertical).is_none());
}

#[test]
fn an_embedded_module_larger_than_its_frame_breaks_containment() {
    let frame = Size::new(240, 100);

    assert_eq!(in_frame("card", frame, frame), None);
    assert!(in_frame("card", Size::new(241, 100), frame).is_some());
    assert!(in_frame("card", Size::new(240, 101), frame).is_some());
}

/// A 20px square `.root` that scrolls, its two rows 15px tall each and `wide` pixels wide.
fn rows(overflow: &str, wide: u8) -> Vec<String> {
    let sheet = format!(
        ".root {{ flex-direction: column; width: 20px; height: 20px; {overflow} }}
.box {{ width: {wide}px; height: 15px; flex-shrink: 0; background-color: #ff0000; }}"
    );
    found(&format!("{BOX}, {BOX}"), &sheet, Zoom::One)
}

#[test]
fn rows_below_a_scrolling_box_are_held_by_it() {
    assert_eq!(rows("overflow-y: scroll;", 20), [""; 0]);
    assert_eq!(rows("overflow-y: hidden;", 20), [""; 0]);
    only(&rows("", 20), "containment: root: rect");
}

#[test]
fn a_row_wider_than_its_scrolling_box_breaks_containment() {
    let found = rows("overflow-y: scroll;", 30);

    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found
            .iter()
            .all(|line| line.starts_with("containment: root"))
    );
}

#[test]
fn a_scrolling_box_larger_than_its_parent_breaks_containment() {
    let list = r#"ui.flex({ class = "list", children = { ui.rect({ class = "box" }) } })"#;
    let sheet = |height: u8| {
        format!(
            ".root {{ width: 20px; height: 20px; }} .box {{ width: 10px; height: 40px; flex-shrink: 0; background-color: #ff0000; }}
.list {{ height: {height}px; flex-shrink: 0; overflow-y: scroll; }}"
        )
    };

    assert_eq!(found(list, &sheet(20), Zoom::One), [""; 0]);
    // A box shorter than its parent, so a row painted past it would show.
    assert_eq!(found(list, &sheet(10), Zoom::One), [""; 0]);
    only(
        &found(list, &sheet(30), Zoom::One),
        "containment: root: flex",
    );
}

#[test]
fn only_a_clipping_box_with_children_is_painted_twice() {
    let list = r#"ui.flex({ class = "list", children = { ui.rect({ class = "box" }) } })"#;
    let tree = laid_out(list, ".list { overflow-y: hidden; } .box { height: 5px; }");

    assert_eq!(clipping_boxes(&tree), [vec![0]]);
    let bare = emptied(&tree, &[0]);
    assert_eq!(bare.children().len(), 1);
    assert!(
        bare.children()
            .iter()
            .all(|list| list.children().is_empty())
    );
}

#[test]
fn a_changed_pixel_counts_only_when_it_is_wholly_outside_the_window() {
    let root = Rect::new(Position::new(10, 10), Size::new(3, 3));
    let middle = Rect::new(Position::new(11, 11), Size::new(1, 1));
    let window = Window::new((root, middle), (3, Scale::new(1.0)));
    let blank = [0_u8; 36];
    let painted = |pixel: usize| {
        let mut image = blank;
        image.as_chunks_mut::<4>().0[pixel] = [255; 4];
        image
    };

    assert_eq!(window.changed_outside(&blank, &painted(4)), 0);
    for neighbour in [1, 3, 5, 7] {
        assert_eq!(window.changed_outside(&blank, &painted(neighbour)), 1);
    }
}
