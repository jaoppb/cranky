//! Every row with an image against its committed reference.

use crate::case::{Case, Check, Orientation};
use crate::compare::Folders;
use crate::matrix::rows;
use crate::render::Painter;
use crate::scene::Scene;
use crate::support::{Mode, Outcome, because, references_dir, target_dir};
use std::collections::BTreeSet;

fn image_rows() -> Vec<(Case, Orientation)> {
    let mut rows = rows();
    rows.retain(|(case, _)| case.check() == Check::Image);
    rows
}

/// What a row is checked against its reference with.
type Verdict = fn(&Folders, &str, &tiny_skia::Pixmap) -> Outcome;

/// Draws every row and hands its image to `verdict`; the messages of the rows that fail.
fn each_image(painter: &Painter, folders: &Folders, verdict: Verdict) -> Vec<String> {
    image_rows()
        .iter()
        .filter_map(|(case, orientation)| {
            draw(painter, case, *orientation)
                .and_then(|image| verdict(folders, &case.reference(*orientation), &image))
                .map_err(because(case.row(*orientation)))
                .err()
        })
        .collect()
}

fn draw(painter: &Painter, case: &Case, orientation: Orientation) -> Outcome<tiny_skia::Pixmap> {
    let scene = Scene::set_up(case, orientation, "lua")?;
    let drawn = painter.draw(case, &scene)?;
    drawn
        .image()
        .cloned()
        .ok_or_else(|| "has no image".to_owned())
}

/// The references no row owns: deleted when updating, failures otherwise.
fn orphan_failures(folders: &Folders, mode: Mode) -> Outcome<Vec<String>> {
    let owned: BTreeSet<String> = image_rows()
        .iter()
        .map(|(case, orientation)| case.reference(*orientation))
        .collect();
    let orphans = folders.orphans(&owned)?;
    if mode == Mode::Update {
        orphans.iter().try_for_each(|name| folders.remove(name))?;
        return Ok(Vec::new());
    }
    Ok(orphans
        .into_iter()
        .map(|name| format!("{name}: no case owns this reference; run `just golden-update`"))
        .collect())
}

#[test]
fn the_images_match_the_references() {
    let mode = Mode::from_env().expect("a known mode");
    if mode == Mode::Gallery {
        return;
    }
    let painter = Painter::new().expect("the pinned font");
    let folders = Folders::new(references_dir(), target_dir().join("golden"));
    let mut failures = if mode == Mode::Update {
        each_image(&painter, &folders, Folders::accept)
    } else {
        Vec::new()
    };
    // After an update too: rows that share a reference must still agree.
    failures.extend(each_image(&painter, &folders, Folders::compare));
    failures.extend(orphan_failures(&folders, mode).expect("the references folder"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
