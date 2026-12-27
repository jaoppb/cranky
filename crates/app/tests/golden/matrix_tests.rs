//! The matrix as data, the two engines against each other, and what each row measures.

use crate::case::{Case, Check, Host, Orientation};
use crate::matrix::{cases, rows};
use crate::render::Painter;
use crate::scene::Scene;
use crate::shot::{self, Shot};
use crate::support::{Outcome, because};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_primitives::FunctionName;
use cranky_render::styling::domain::ClassNameList;
use cranky_render::vdom::adapters::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::{
    ClickHandlers, ElementSelectors, Interactions, ScriptCall, TextContent, UiAction, VNode,
};
use cranky_render::vdom::ports::VdomDiffPort;
use std::collections::BTreeSet;

#[test]
fn the_matrix_holds_the_approved_cases_rows_and_images() {
    let images: BTreeSet<String> = rows()
        .iter()
        .filter(|(case, _)| case.check() == Check::Image)
        .map(|(case, orientation)| case.reference(*orientation))
        .collect();
    assert_eq!((cases().len(), rows().len(), images.len()), (112, 224, 137));
}

#[test]
fn the_shots_add_the_composed_the_state_and_the_tooltip_images() {
    let painter = Painter::new().expect("the pinned font");
    let count = |shots: Vec<Outcome<Shot>>| {
        let drawn: Outcome<Vec<Shot>> = shots.into_iter().collect();
        let names: BTreeSet<String> = drawn
            .expect("every shot")
            .iter()
            .map(|shot| shot.reference().to_owned())
            .collect();
        names.len()
    };

    assert_eq!(count(shot::composed(&painter)), 7);
    assert_eq!(count(shot::pointer(&painter)), 29);
    assert_eq!(count(shot::shared(&painter)), 7);
}

#[test]
fn case_names_are_unique_per_module() {
    let names: BTreeSet<_> = cases()
        .iter()
        .map(|case| (case.module(), case.name()))
        .collect();
    assert_eq!(names.len(), cases().len());
}

#[test]
fn every_embedded_module_has_a_case() {
    let embedded: BTreeSet<&str> = cranky_embedded::modules::file_names()
        .filter_map(|file| file.split_once('.').map(|(name, _)| name))
        .collect();
    let covered: BTreeSet<&str> = cases().iter().map(Case::module).collect();
    assert_eq!(covered, embedded);
}

#[test]
fn every_case_has_a_row_in_both_orientations() {
    let found: BTreeSet<String> = rows()
        .iter()
        .map(|(case, orientation)| case.row(*orientation))
        .collect();
    for case in cases() {
        for orientation in Orientation::BOTH {
            assert!(found.contains(&case.row(orientation)));
        }
    }
}

#[test]
fn popup_and_panel_rows_share_one_reference_and_bar_rows_do_not() {
    for case in cases() {
        let [horizontal, vertical] =
            Orientation::BOTH.map(|orientation| case.reference(orientation));
        let shared = case.host() != Host::Bar;
        assert_eq!(horizontal == vertical, shared, "{}", case.module());
    }
}

/// How `rhai` differs from `lua`, ignoring the ids the nodes get on every render.
fn difference(lua: &VNode, rhai: &VNode) -> Option<String> {
    let result = DefaultVdomDiffAdapter::new().diff(Some(lua), rhai);
    (!result.is_unchanged()).then(|| format!("{result:?}"))
}

/// A clickable text of `content`, with the class `class`, calling `function`.
fn button(content: &str, class: &str, function: &str) -> VNode {
    let classes = ClassNameList::parse(class).unwrap_or_default();
    let call = UiAction::ScriptCall(ScriptCall::new(FunctionName::new(function)));
    VNode::new_text(
        TextContent::new(content.to_owned()),
        ElementSelectors::new(Some(classes), None),
        Interactions::new(Some(ClickHandlers::from_single(call)), None, None),
    )
}

#[test]
fn the_engine_comparison_fails_on_one_action_class_or_text() {
    let lua = button("text", "class", "function");
    assert_eq!(difference(&lua, &button("text", "class", "function")), None);
    assert!(difference(&lua, &button("other", "class", "function")).is_some());
    assert!(difference(&lua, &button("text", "other", "function")).is_some());
    assert!(difference(&lua, &button("text", "class", "other")).is_some());
}

#[test]
fn every_metrics_case_but_no_data_publishes_readings() {
    for case in cases()
        .iter()
        .filter(|case| case.module().starts_with("metrics"))
    {
        let published = case.publish(&SignalHub::new(Config::default()));
        assert_eq!(
            published.is_empty(),
            case.name() == "no-data",
            "{}",
            case.name()
        );
    }
}

fn compare_engines(case: &Case, orientation: Orientation) -> Outcome {
    let lua = Scene::set_up(case, orientation, "lua")?.tree()?;
    let rhai = Scene::set_up(case, orientation, "rhai")?.tree()?;
    difference(&lua, &rhai).map_or(Ok(()), Err)
}

#[test]
fn every_rhai_script_renders_the_tree_of_the_lua_one() {
    let failures: Vec<String> = rows()
        .iter()
        .filter_map(|(case, orientation)| {
            compare_engines(case, *orientation)
                .map_err(because(case.row(*orientation)))
                .err()
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn measure(painter: &Painter, case: &Case, orientation: Orientation) -> Outcome {
    let scene = Scene::set_up(case, orientation, "lua")?;
    let drawn = painter.draw(case, &scene)?;
    case.declared(drawn.size())?;
    let pictured = drawn.image().is_some();
    (pictured == (case.check() == Check::Image))
        .then_some(())
        .ok_or_else(|| format!("has an image: {pictured}"))
}

#[test]
fn every_row_measures_what_it_declares() {
    let painter = Painter::new().expect("the pinned font");
    let failures: Vec<String> = rows()
        .iter()
        .filter(|(case, _)| case.check() != Check::TreeOnly)
        .filter_map(|(case, orientation)| {
            measure(&painter, case, *orientation)
                .map_err(because(case.row(*orientation)))
                .err()
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
