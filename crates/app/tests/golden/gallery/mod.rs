//! The whole look at once: every module and case on one contact sheet and one HTML page.
//!
//! The composed bar and panel come first, the hover, focus and tooltip images last.

mod html;
mod sheet;

use crate::case::{Case, Check, Orientation};
use crate::compare::save;
use crate::matrix::cases;
use crate::render::Painter;
use crate::scene::Scene;
use crate::shot::{self, Shot};
use crate::support::{Outcome, because};
use std::collections::BTreeSet;
use std::path::Path;
use tiny_skia::Pixmap;

/// One case with what it draws: an image per reference, none for a case that draws nothing.
struct Entry {
    case: Case,
    images: Vec<(Orientation, Pixmap)>,
}

/// The images beyond the cases, by the section that shows them.
struct Extras {
    composed: Vec<Shot>,
    pointer: Vec<Shot>,
}

/// The orientations whose images differ: popups and panels share one.
fn shown(case: &Case) -> Vec<Orientation> {
    let [horizontal, vertical] = Orientation::BOTH;
    if case.reference(horizontal) == case.reference(vertical) {
        return vec![horizontal];
    }
    Orientation::BOTH.to_vec()
}

fn image(painter: &Painter, case: &Case, orientation: Orientation) -> Outcome<Pixmap> {
    let scene = Scene::set_up(case, orientation, "lua")?;
    let drawn = painter.draw(case, &scene)?;
    drawn
        .image()
        .cloned()
        .ok_or_else(|| "has no image".to_owned())
}

fn entry(painter: &Painter, case: Case) -> Outcome<Entry> {
    let sides = match case.check() {
        Check::Image => shown(&case),
        Check::DrawsNothing | Check::TreeOnly => Vec::new(),
    };
    let images = sides
        .into_iter()
        .map(|side| {
            image(painter, &case, side)
                .map(|image| (side, image))
                .map_err(because(case.row(side)))
        })
        .collect::<Outcome<_>>()?;
    Ok(Entry { case, images })
}

/// The cases with an image or a `draws nothing` cell, each module's together, modules in the
/// order the table first names them: one section per module.
fn sections() -> Vec<Case> {
    let mut listed = cases();
    listed.retain(|case| case.check() != Check::TreeOnly);
    let mut modules: Vec<&str> = listed.iter().map(Case::module).collect();
    let mut seen = BTreeSet::new();
    modules.retain(|module| seen.insert(*module));
    modules
        .into_iter()
        .flat_map(|module| {
            let of_module = listed.iter().filter(move |case| case.module() == module);
            of_module.copied()
        })
        .collect()
}

fn extras(painter: &Painter) -> Outcome<Extras> {
    Ok(Extras {
        composed: shot::composed(painter)
            .into_iter()
            .collect::<Outcome<_>>()?,
        pointer: shot::pointer(painter)
            .into_iter()
            .chain(shot::shared(painter))
            .collect::<Outcome<_>>()?,
    })
}

/// Writes `sheet.png`, `index.html` and `images/` into `folder`.
pub(crate) fn write(painter: &Painter, folder: &Path) -> Outcome {
    let entries = sections()
        .into_iter()
        .map(|case| entry(painter, case))
        .collect::<Outcome<Vec<_>>>()?;
    let extras = extras(painter)?;
    for shot in extras.composed.iter().chain(&extras.pointer) {
        save(&folder.join("images").join(shot.reference()), shot.image())?;
    }
    for found in &entries {
        for (orientation, image) in &found.images {
            let path = folder
                .join("images")
                .join(found.case.reference(*orientation));
            save(&path, image)?;
        }
    }
    let sheet = sheet::draw(painter, (&entries, &extras))?;
    save(&folder.join("sheet.png"), &sheet)?;
    let page = html::page(&entries, &extras);
    std::fs::write(folder.join("index.html"), page).map_err(because("index.html"))
}
