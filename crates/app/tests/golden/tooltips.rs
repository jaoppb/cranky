//! One image per place of a script that builds a tooltip, as the maintainer approved them on #566.

use crate::case::{Case, Orientation};
use crate::matrix::cases;
use crate::render::{Look, Painter, Pass, Stage, pixmap};
use crate::scene::Scene;
use crate::shot::Shot;
use crate::support::{Outcome, because};
use crate::tree;
use cranky_module_runtime::domain::paint_floating;
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::Scale;
use cranky_render::vdom::domain::{NodeRef, SurfaceSpace, VNode};
use std::collections::{BTreeMap, BTreeSet};

/// A place that builds a tooltip, and the row and element whose tooltip its image shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    module: &'static str,
    case: &'static str,
    orientation: Orientation,
    class: &'static str,
}

impl Place {
    /// The first element of class `row.2` with a tooltip in the case `row.0` of `module`.
    pub(crate) const fn new(
        module: &'static str,
        row: (&'static str, Orientation, &'static str),
    ) -> Self {
        Self {
            module,
            case: row.0,
            orientation: row.1,
            class: row.2,
        }
    }

    fn reference(&self) -> String {
        let suffix = match self.orientation {
            Orientation::Horizontal => "",
            Orientation::Vertical => "-vertical",
        };
        format!(
            "{}/{}{suffix}-tooltip-{}.png",
            self.module, self.case, self.class
        )
    }
}

const ACROSS: Orientation = Orientation::Horizontal;
const DOWN: Orientation = Orientation::Vertical;

/// The approved places.
pub(crate) const PLACES: &[Place] = &[
    Place::new("workspace", ("default", ACROSS, "item")),
    Place::new("systray", ("no-data", ACROSS, "empty")),
    Place::new("systray", ("default", ACROSS, "item")),
    Place::new("metrics_card", ("default", ACROSS, "tile")),
    Place::new("metrics_card", ("disk-only", ACROSS, "tile")),
    Place::new("battery", ("default", DOWN, "container")),
    Place::new("brightness", ("default", DOWN, "container")),
    Place::new("volume", ("default", ACROSS, "container")),
    Place::new("notifications", ("default", ACROSS, "container")),
    Place::new("mpris", ("default", ACROSS, "button")),
    Place::new("mpris", ("default", ACROSS, "track-info")),
];

/// The modules whose script, one of `scripts`, builds another number of tooltips than `places`
/// declares for them.
pub(crate) fn undeclared(scripts: &[(&str, &str)], places: &[Place]) -> Vec<String> {
    // Two places of one class show the same tooltip under other inputs.
    let mut declared: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for place in places {
        declared
            .entry(place.module)
            .or_default()
            .insert(place.class);
    }
    scripts
        .iter()
        .filter_map(|(module, script)| {
            let built = script.matches("class = \"tooltip\"").count();
            let listed = declared.get(module).map_or(0, BTreeSet::len);
            (built != listed).then(|| {
                format!("{module}: builds {built} tooltips and the case table declares {listed}")
            })
        })
        .collect()
}

/// The element of `tree` the place hovers.
fn element(tree: &VNode, place: &Place) -> Option<NodeRef> {
    let class = [place.class.to_owned()];
    let wanted = |node: &VNode| node.tooltip().is_some() && tree::has_classes(node, &class);
    tree::first(tree, SurfaceSpace::Bar, &wanted).map(|(_, node)| node)
}

/// The tooltip of the element `node` of `scene`, painted.
fn painted(painter: &Painter, scene: &Scene, (case, node): (&Case, NodeRef)) -> Outcome<Shot> {
    let mut stage = Stage::new(scene, &Look::hovering(node));
    let pass = Pass::measure(SizeConstraint::new(case.host_width(), None));
    let outcome = painter.run(&mut stage, pass)?;
    let tooltip = outcome.tooltip_layout().ok_or("draws no tooltip")?;
    let mut canvases = painter.canvases();
    let (buffer, _) = paint_floating(tooltip, &mut canvases, Scale::new(1.0))
        .ok_or("draws no tooltip: it has no area")?;
    Ok(Shot::new(String::new(), pixmap(&buffer)?))
}

/// The image of one place; a row that draws no tooltip there fails.
pub(crate) fn shot(painter: &Painter, place: &Place) -> Outcome<Shot> {
    let case = cases()
        .into_iter()
        .find(|case| (case.module(), case.name()) == (place.module, place.case))
        .ok_or("no such case")?;
    let scene = Scene::set_up(&case, place.orientation, "lua")?;
    let node = element(&scene.tree()?, place)
        .ok_or_else(|| format!("draws no tooltip on `.{}`", place.class))?;
    let found = painted(painter, &scene, (&case, node))?;
    Ok(Shot::new(place.reference(), found.image().clone()))
}

/// The tooltip images of every approved place.
pub(crate) fn shots(painter: &Painter) -> Vec<Outcome<Shot>> {
    PLACES
        .iter()
        .map(|place| shot(painter, place).map_err(because(place.reference())))
        .collect()
}
