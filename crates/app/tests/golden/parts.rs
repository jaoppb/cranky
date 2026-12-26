//! The shared parts (#631), drawn by a fixture module.
//!
//! It draws each part once, and one image per `:hover` or `:focus` selector of the shared sheets.
//! The sheets are tested here, not under each module that lists them, since a module draws only
//! some of the parts.

use crate::case::{Case, Host, Orientation};
use crate::render::{Look, Painter, Stage};
use crate::scene::Scene;
use crate::shot::Shot;
use crate::signals::nothing;
use crate::states::{self, Selector};
use crate::support::{Outcome, because};
use crate::tree;
use cranky_render::vdom::domain::{NodeRef, SurfaceSpace};
use tiny_skia::Pixmap;

/// The sheets modules share, whose states the fixture draws.
pub(crate) const SHEETS: [&str; 3] = ["card", "parts", "slider"];

const NAME: &str = "parts_fixture";
const SHEET: &str = include_str!("fixtures/parts_fixture.css");
const LUA: &str = include_str!("fixtures/parts_fixture.lua");
const RHAI: &str = include_str!("fixtures/parts_fixture.rhai");

fn case() -> Case {
    Case::new(("parts", "default"), Host::Popup, nothing)
}

fn scene(engine: &str) -> Outcome<Scene> {
    let script = if engine == "lua" { LUA } else { RHAI };
    Scene::written_in((NAME, engine), Orientation::Horizontal, (script, SHEET))
}

/// The fixture as the script of `engine` draws it, under the pointer and focus of `look`.
pub(crate) fn drawn(painter: &Painter, engine: &str, look: &Look) -> Outcome<Pixmap> {
    let scene = scene(engine)?;
    let drawn = painter.draw_as(&case(), &mut Stage::new(&scene, look))?;
    drawn
        .image()
        .cloned()
        .ok_or_else(|| "the fixture has no image".to_owned())
}

/// The first element of the fixture that `selector` matches.
fn matched(selector: &Selector) -> Outcome<NodeRef> {
    let tree = scene("lua")?.tree()?;
    let wanted = |node: &_| tree::has_classes(node, selector.classes());
    tree::first(&tree, SurfaceSpace::Bar, &wanted)
        .map(|(_, node)| node)
        .ok_or_else(|| format!("parts {}: the fixture has no such element", selector.name()))
}

fn state_shot(painter: &Painter, selector: &Selector) -> Outcome<Shot> {
    let node = matched(selector)?;
    let styled = drawn(painter, "lua", &selector.look(node))?;
    if styled == drawn(painter, "lua", &selector.plain_look())? {
        return Err(format!(
            "parts {}: the state changes nothing",
            selector.name()
        ));
    }
    Ok(Shot::new(
        format!("parts/default-{}.png", selector.name()),
        styled,
    ))
}

/// The fixture at rest, then in each state of the shared sheets.
pub(crate) fn shots(painter: &Painter) -> Vec<Outcome<Shot>> {
    let rest = drawn(painter, "lua", &Look::at_rest())
        .map(|image| Shot::new("parts/default.png".to_owned(), image))
        .map_err(because("parts"));
    let mut shots = vec![rest];
    for sheet in SHEETS {
        let found = cranky_embedded::styles::source(sheet)
            .ok_or_else(|| format!("no sheet {sheet}"))
            .and_then(states::selectors);
        match found {
            Ok(selectors) => {
                shots.extend(selectors.iter().map(|each| state_shot(painter, each)));
            }
            Err(failure) => shots.push(Err(failure)),
        }
    }
    shots
}
