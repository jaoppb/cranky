//! The invariants over the matrix, the composed bar and the composed panel.

use crate::case::{Case, Check, Content, Host, Orientation};
use crate::composed::{self, Composition, Zoom};
use crate::invariants::{Inspector, bar_cross, in_frame, output_fit};
use crate::matrix::rows;
use crate::render::{Look, Painter, Pass, Stage};
use crate::scene::Scene;
use crate::support::{Outcome, because};
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::{Position, Rect};
use cranky_render::layout_engine::domain::RenderNode;

/// The tree of `case` as it is drawn: the open popup's content, or the module's painted tree.
fn tree_of(painter: &Painter, case: &Case, orientation: Orientation) -> Outcome<RenderNode> {
    let scene = Scene::set_up(case, orientation, "lua")?;
    let mut stage = Stage::new(&scene, &Look::at_rest());
    let size_pass = Pass::measure(SizeConstraint::new(case.host_width(), None));
    let measured = painter.run(&mut stage, size_pass)?;
    if case.content() == Content::OpenPopup {
        let popup = measured.popup_layout().ok_or("the popup is not open")?;
        return Ok(popup.node().clone());
    }
    let size = *measured.render_tree().rect().size();
    if size.width() == 0 || size.height() == 0 {
        return Ok(measured.render_tree().clone());
    }
    let width = case.host_width().unwrap_or_else(|| size.width());
    let pass = Pass::paint(
        Rect::new(Position::new(0, 0), size),
        SizeConstraint::new(Some(width), None),
    );
    Ok(painter.run(&mut stage, pass)?.render_tree().clone())
}

/// Everything the row of `case` in `orientation` breaks.
fn row_violations(painter: &Painter, case: &Case, orientation: Orientation) -> Vec<String> {
    let tree = match tree_of(painter, case, orientation) {
        Ok(tree) => tree,
        Err(failure) => return vec![failure],
    };
    let mut inspector = Inspector::new(painter, Zoom::One);
    inspector.inspect(&tree, "root");
    let mut found = inspector.into_found();
    let size = *tree.rect().size();
    found.extend(match case.host() {
        Host::Bar => bar_cross(size, orientation),
        Host::Popup | Host::Panel => output_fit(size, orientation),
    });
    found
}

/// Everything a parent and the modules it embeds break, at `zoom`.
fn composition_violations(painter: &Painter, composition: &Composition, zoom: Zoom) -> Vec<String> {
    let mut inspector = Inspector::new(painter, zoom);
    inspector.inspect(composition.tree(), "root");
    let mut frames = Vec::new();
    for child in composition.children() {
        let name = child.layout().key().name().as_str().to_owned();
        inspector.inspect(child.tree(), &name);
        let frame = *child.layout().bounds().rect().size();
        frames.extend(in_frame(&name, *child.tree().rect().size(), frame));
    }
    let mut found = inspector.into_found();
    found.extend(frames);
    found
}

#[test]
fn every_row_of_the_matrix_holds_the_invariants() {
    let painter = Painter::new().expect("the pinned font");
    // The standalone rows of `bar` and `quick_actions` are read composed.
    let failures: Vec<String> = rows()
        .into_iter()
        .filter(|(case, _)| case.check() != Check::TreeOnly)
        .flat_map(|(case, orientation)| {
            row_violations(&painter, &case, orientation)
                .into_iter()
                .map(move |line| format!("{}: {line}", case.row(orientation)))
        })
        .collect();

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_composed_bar_holds_the_invariants_at_both_scales() {
    let painter = Painter::new().expect("the pinned font");
    let mut failures = Vec::new();
    for orientation in Orientation::BOTH {
        for zoom in [Zoom::One, Zoom::Two] {
            let found = composed::bar(&painter, orientation, zoom)
                .map(|bar| composition_violations(&painter, &bar, zoom))
                .map_err(because("the composed bar"))
                .unwrap_or_else(|failure| vec![failure]);
            let label = format!("bar default composed ({orientation:?}, {zoom:?})");
            failures.extend(found.into_iter().map(|line| format!("{label}: {line}")));
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_composed_panel_holds_the_invariants() {
    let painter = Painter::new().expect("the pinned font");
    let panel = composed::quick_actions(&painter).expect("the composed panel");
    let mut failures = composition_violations(&painter, &panel, Zoom::One);
    failures.extend(output_fit(
        *panel.tree().rect().size(),
        Orientation::Vertical,
    ));

    assert!(
        failures.is_empty(),
        "quick_actions default composed: {}",
        failures.join("\n")
    );
}
