//! `just gallery`, and the files it writes.

use crate::case::Check;
use crate::gallery::write;
use crate::inputs::INPUTS;
use crate::matrix::{cases, rows};
use crate::render::Painter;
use crate::support::{Mode, target_dir};
use cranky_test_utils::TestHome;
use std::collections::BTreeSet;
use std::path::Path;

#[test]
fn every_case_has_its_inputs_written_down() {
    let described: BTreeSet<_> = INPUTS
        .iter()
        .map(|(module, name, _)| (*module, *name))
        .collect();
    let listed: BTreeSet<_> = cases()
        .iter()
        .map(|case| (case.module(), case.name()))
        .collect();
    assert_eq!(described, listed);
}

/// The composed and pointer images are written and listed, the composed ones first.
fn assert_shots_are_shown(folder: &Path, page: &str) {
    for image in [
        "bar/default-composed.png",
        "quick_actions/default-composed.png",
        "mpris/default-tooltip-track-info.png",
        "calendar/default-hover-title.png",
        "parts/default.png",
    ] {
        assert!(folder.join("images").join(image).exists(), "{image}");
        assert!(page.contains(&format!("src=\"images/{image}\"")), "{image}");
    }
    let composed = page
        .find("<h2>composed</h2>")
        .expect("the composed section");
    let first_module = page.find("<h2>workspace</h2>").expect("a module section");
    assert!(composed < first_module);
}

#[test]
fn the_gallery_writes_the_sheet_the_page_and_every_image() {
    let home = TestHome::new("golden-gallery");
    let folder = if Mode::from_env() == Ok(Mode::Gallery) {
        target_dir().join("gallery")
    } else {
        home.path().join("gallery")
    };
    // A file of an earlier run must not survive into this one.
    let _ = std::fs::remove_dir_all(&folder);
    write(&Painter::new().expect("the pinned font"), &folder).expect("the gallery");

    let sheet = tiny_skia::Pixmap::load_png(folder.join("sheet.png")).expect("the sheet");
    assert_eq!(sheet.width(), 1920);
    let page = std::fs::read_to_string(folder.join("index.html")).expect("the page");
    let shown = rows()
        .iter()
        .filter(|(case, _)| case.check() == Check::Image)
        .map(|(case, orientation)| case.reference(*orientation))
        .collect::<BTreeSet<_>>();
    for image in shown {
        assert!(folder.join("images").join(&image).exists(), "{image}");
        assert!(page.contains(&format!("src=\"images/{image}\"")), "{image}");
    }
    assert_shots_are_shown(&folder, &page);
    assert!(!page.contains("<script"));
    assert_eq!(page.matches("<h2>battery</h2>").count(), 1);
}
