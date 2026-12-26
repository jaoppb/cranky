//! The hover, focus and tooltip images, and what each of their rules fails on.

use crate::case::{Case, Orientation};
use crate::matrix::cases;
use crate::render::Painter;
use crate::states::{Selector, selector_shots, selectors, shot};
use crate::support::{Outcome, because};
use crate::tooltips::{self, PLACES, Place};
use crate::tree;
use crate::{scene::Scene, shot::Shot};
use cranky_render::vdom::domain::SurfaceSpace;

fn painter() -> Painter {
    Painter::new().expect("the pinned font")
}

fn case(module: &str, name: &str) -> Case {
    cases()
        .into_iter()
        .find(|case| (case.module(), case.name()) == (module, name))
        .expect("a case of the matrix")
}

fn message(shot: Outcome<Shot>) -> String {
    shot.map(|found| found.reference().to_owned())
        .expect_err("a failure")
}

#[test]
fn the_selectors_of_a_sheet_are_each_read_once() {
    let sheet = "/* .no:hover {} */\n.a:hover, .b.c:focus {\n}\n.a:hover { }\n.d { }";
    let found = selectors(sheet).expect("readable");

    let expected =
        [".a:hover", ".b.c:focus"].map(|text| Selector::parse(text).expect("a selector"));
    assert_eq!(found, expected.into_iter().collect());
}

#[test]
fn a_selector_that_is_not_compound_classes_fails() {
    for text in ["text:hover", ".a .b:hover", ".a:hover::handle", ".a:active"] {
        assert!(Selector::parse(text).is_err(), "{text}");
    }
}

#[test]
fn a_selector_no_case_matches_fails() {
    let selector = Selector::parse(".nowhere:hover").expect("a selector");
    let units = [case("clock", "default")];

    let mut shots = selector_shots(&painter(), ("clock", &selector), &[&units]);

    let failure = message(shots.pop().expect("one result"));
    assert!(
        failure.contains("no case has an element it matches"),
        "{failure}"
    );
    assert!(shots.is_empty());
}

#[test]
fn a_state_that_changes_nothing_fails() {
    // The workspaces' sheet has no rule for its container under the pointer.
    let case = case("workspace", "default");
    let selector = Selector::parse(".container:hover").expect("a selector");
    let tree = Scene::set_up(&case, Orientation::Horizontal, "lua")
        .and_then(|scene| scene.tree())
        .map_err(because("workspace"))
        .expect("a tree");
    let wanted = |node: &_| tree::has_classes(node, &["container".to_owned()]);
    let (_, node) = tree::first(&tree, SurfaceSpace::Bar, &wanted).expect("a container");

    let failure = message(shot(&painter(), &case, (&selector, node)));

    assert!(failure.contains("with the state off"), "{failure}");
}

#[test]
fn a_declared_tooltip_its_row_does_not_draw_fails() {
    // A battery opens its tooltip on a vertical bar only.
    let place = Place::new("battery", ("default", Orientation::Horizontal, "container"));

    let failure = message(tooltips::shot(&painter(), &place));

    assert!(failure.contains("draws no tooltip"), "{failure}");
}

fn scripts() -> Vec<(&'static str, &'static str)> {
    cranky_embedded::modules::file_names()
        .filter_map(|file| file.strip_suffix(".lua"))
        .filter_map(|name| Some((name, cranky_embedded::modules::source(name, "lua")?)))
        .collect()
}

#[test]
fn the_case_table_declares_every_tooltip_a_script_builds() {
    assert_eq!(
        tooltips::undeclared(&scripts(), PLACES),
        Vec::<String>::new()
    );
    assert_eq!(PLACES.len(), 10);
}

#[test]
fn a_tooltip_missing_from_the_case_table_fails() {
    let without_volume: Vec<Place> = PLACES
        .iter()
        .filter(|place| !format!("{place:?}").contains("volume"))
        .copied()
        .collect();

    let failures = tooltips::undeclared(&scripts(), &without_volume);

    assert_eq!(
        failures,
        ["volume: builds 1 tooltips and the case table declares 0"]
    );
}
