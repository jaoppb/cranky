//! The images beyond the rows of the matrix: composed, under the pointer or focus, and tooltips.

use crate::case::Orientation;
use crate::composed::{self, Zoom};
use crate::render::Painter;
use crate::render::{Look, Pass, Stage, pixmap};
use crate::scene::Scene;
use crate::support::{Outcome, because};
use crate::{parts, states, tooltips};
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::{Position, Rect};
use tiny_skia::Pixmap;

/// One image and the reference it is compared with, named under the references folder.
#[derive(Debug)]
pub(crate) struct Shot {
    reference: String,
    image: Pixmap,
}

impl Shot {
    pub(crate) const fn new(reference: String, image: Pixmap) -> Self {
        Self { reference, image }
    }

    pub(crate) fn reference(&self) -> &str {
        &self.reference
    }

    pub(crate) const fn image(&self) -> &Pixmap {
        &self.image
    }
}

/// The composed bars, each with the orientation and scale its name stands for.
const BARS: [(Orientation, Zoom, &str); 4] = [
    (Orientation::Horizontal, Zoom::One, "default-composed"),
    (
        Orientation::Vertical,
        Zoom::One,
        "default-composed-vertical",
    ),
    (Orientation::Horizontal, Zoom::Two, "default-composed@2x"),
    (
        Orientation::Vertical,
        Zoom::Two,
        "default-composed-vertical@2x",
    ),
];

/// The composed bar in both orientations at both scales, then the composed panel.
pub(crate) fn composed(painter: &Painter) -> Vec<Outcome<Shot>> {
    let bars = BARS.into_iter().map(|(orientation, zoom, name)| {
        composed::bar(painter, orientation, zoom)
            .map(|found| Shot::new(format!("bar/{name}.png"), found.image().clone()))
            .map_err(because(name))
    });
    let panel = composed::quick_actions(painter)
        .map(|found| {
            let name = "quick_actions/default-composed.png".to_owned();
            Shot::new(name, found.image().clone())
        })
        .map_err(because("quick_actions"));
    let cogs = ["default", "pressed"].map(|name| sharp_cog(painter, name));
    bars.chain([panel]).chain(cogs).collect()
}

/// The `drawer_toggle` case `name` at scale 2, which shows whether its cog stays sharp.
fn sharp_cog(painter: &Painter, name: &str) -> Outcome<Shot> {
    let case = composed::case_of("drawer_toggle", name)?;
    let scene = Scene::set_up(&case, Orientation::Horizontal, "lua")?;
    let mut stage = Stage::new(&scene, &Look::at_rest());
    let measured = painter.run(&mut stage, Pass::measure(SizeConstraint::none()))?;
    let size = *measured.render_tree().rect().size();
    let bounds = Rect::new(Position::new(0, 0), size);
    let pass = Pass::paint(bounds, SizeConstraint::new(Some(size.width()), None));
    let outcome = painter.run(&mut stage, pass.zoomed(Zoom::Two.scale()))?;
    let (buffer, _) = outcome.buffer().ok_or("nothing was painted")?;
    let reference = format!("drawer_toggle/{name}@2x.png");
    Ok(Shot::new(reference, pixmap(buffer)?))
}

/// The shared-parts fixture and its states.
pub(crate) fn shared(painter: &Painter) -> Vec<Outcome<Shot>> {
    parts::shots(painter)
}

/// The hover and focus images, then the tooltips.
pub(crate) fn pointer(painter: &Painter) -> Vec<Outcome<Shot>> {
    let mut shots = states::shots(painter);
    shots.extend(tooltips::shots(painter));
    shots
}
