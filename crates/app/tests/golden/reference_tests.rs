//! Every row with an image against its committed reference.

use crate::case::{Case, Check, Orientation};
use crate::compare::Folders;
use crate::matrix::rows;
use crate::render::Painter;
use crate::scene::Scene;
use crate::shot::{self, Shot};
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

/// The references no row or shot owns: deleted when updating, failures otherwise.
fn orphan_failures(folders: &Folders, (mode, shots): (Mode, &[Shot])) -> Outcome<Vec<String>> {
    let mut owned: BTreeSet<String> = image_rows()
        .iter()
        .map(|(case, orientation)| case.reference(*orientation))
        .collect();
    owned.extend(shots.iter().map(|shot| shot.reference().to_owned()));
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

/// The composed and pointer images, and the messages of those that could not be drawn.
fn drawn_shots(painter: &Painter) -> (Vec<Shot>, Vec<String>) {
    let mut all = shot::composed(painter);
    all.extend(shot::pointer(painter));
    all.extend(shot::shared(painter));
    let mut shots = Vec::new();
    let mut failures = Vec::new();
    for found in all {
        match found {
            Ok(shot) => shots.push(shot),
            Err(failure) => failures.push(failure),
        }
    }
    (shots, failures)
}

/// Compares every shot with its reference, accepting it first when updating.
fn shot_failures(folders: &Folders, (mode, shots): (Mode, &[Shot])) -> Vec<String> {
    shots
        .iter()
        .filter_map(|shot| {
            let accepted = match mode {
                Mode::Update => folders.accept(shot.reference(), shot.image()),
                Mode::Check | Mode::Gallery => Ok(()),
            };
            accepted
                .and_then(|()| folders.compare(shot.reference(), shot.image()))
                .err()
        })
        .collect()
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
    let (shots, undrawn) = drawn_shots(&painter);
    failures.extend(shot_failures(&folders, (mode, &shots)));
    // A shot that could not be drawn still owns its reference: nothing is deleted then.
    let sweep = if undrawn.is_empty() {
        mode
    } else {
        Mode::Check
    };
    failures.extend(undrawn);
    let orphans = orphan_failures(&folders, (sweep, &shots));
    failures.extend(orphans.expect("the references folder"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
