//! Each invariant on a layout broken on purpose, and on the nearest layout that holds.

use crate::case::Orientation;
use crate::composed::Zoom;
use crate::invariants::{Inspector, bar_cross, in_frame, output_fit};
use crate::render::{Look, Painter, Pass, Stage};
use crate::scene::Scene;
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::Size;

/// What the inspector finds, at `zoom`, in a `.root` holding `children` styled by `sheet`.
fn found(children: &str, sheet: &str, zoom: Zoom) -> Vec<String> {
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
    let mut inspector = Inspector::new(&painter, zoom);
    inspector.inspect(outcome.render_tree(), "root");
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
