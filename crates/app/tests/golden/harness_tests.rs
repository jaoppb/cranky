//! The harness on small images made here, in a temporary folder.

use crate::case::{Case, Host};
use crate::compare::{Folders, save};
use crate::render::font_dir;
use crate::signals::nothing;
use cranky_primitives::geometry::Size;
use cranky_test_utils::TestHome;
use std::collections::BTreeSet;
use tiny_skia::{Color, Pixmap};

const NAME: &str = "module/case.png";

fn image(width: u32, color: Color) -> Pixmap {
    let mut image = Pixmap::new(width, 4).expect("a small image");
    image.fill(color);
    image
}

fn red(width: u32) -> Pixmap {
    image(width, Color::from_rgba8(255, 0, 0, 255))
}

/// The folders under `home`, with `reference` committed as [`NAME`].
fn folders(home: &TestHome, reference: Option<&Pixmap>) -> Folders {
    let references = home.path().join("references");
    if let Some(reference) = reference {
        save(&references.join(NAME), reference).expect("the reference");
    }
    Folders::new(references, home.path().join("failures"))
}

#[test]
fn an_equal_image_passes_even_with_translucent_pixels() {
    let home = TestHome::new("golden-harness");
    let actual = image(4, Color::from_rgba8(33, 66, 99, 71));
    assert_eq!(folders(&home, Some(&actual)).compare(NAME, &actual), Ok(()));
}

#[test]
fn a_changed_pixel_fails_with_its_count_box_and_images() {
    let home = TestHome::new("golden-harness");
    let mut actual = red(4);
    let position = usize::try_from(4_u32 * 2 + 1).expect("an index") * 4;
    actual.data_mut()[position] = 0;

    let message = folders(&home, Some(&red(4)))
        .compare(NAME, &actual)
        .expect_err("a mismatch");

    assert!(message.contains("module/case.png: 1 pixels differ, within x 1..=1 y 2..=2"));
    assert!(home.path().join("failures/module/case.actual.png").exists());
    assert!(home.path().join("failures/module/case.diff.png").exists());
}

#[test]
fn another_size_is_a_mismatch_reported_with_both_sizes() {
    let home = TestHome::new("golden-harness");
    let message = folders(&home, Some(&red(4)))
        .compare(NAME, &red(5))
        .expect_err("a mismatch");
    assert!(message.contains("reference 4x4, actual 5x4"), "{message}");
}

#[test]
fn a_missing_reference_fails_and_names_the_update_recipe() {
    let home = TestHome::new("golden-harness");
    let message = folders(&home, None)
        .compare(NAME, &red(4))
        .expect_err("no reference");
    assert!(message.contains("just golden-update"), "{message}");
}

#[test]
fn an_lfs_pointer_fails_and_names_how_to_fetch_it() {
    let home = TestHome::new("golden-harness");
    let folders = folders(&home, Some(&red(4)));
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 1\n";
    std::fs::write(home.path().join("references").join(NAME), pointer).expect("a pointer");

    let message = folders.compare(NAME, &red(4)).expect_err("a pointer");

    assert!(message.contains("git lfs install --local"), "{message}");
    assert!(message.contains("git lfs pull"), "{message}");
}

#[test]
fn a_png_no_case_owns_is_an_orphan() {
    let home = TestHome::new("golden-harness");
    let folders = folders(&home, Some(&red(4)));
    let nobody = BTreeSet::new();
    assert_eq!(folders.orphans(&nobody), Ok(vec![NAME.to_owned()]));
    let owner = BTreeSet::from([NAME.to_owned()]);
    assert_eq!(folders.orphans(&owner), Ok(Vec::new()));
}

#[test]
fn accepting_writes_what_is_missing_or_changed_and_removing_deletes() {
    let home = TestHome::new("golden-harness");
    let folders = folders(&home, None);
    folders.accept(NAME, &red(4)).expect("written");
    assert_eq!(folders.compare(NAME, &red(4)), Ok(()));
    folders.accept(NAME, &red(5)).expect("rewritten");
    assert_eq!(folders.compare(NAME, &red(5)), Ok(()));
    folders.remove(NAME).expect("removed");
    assert_eq!(folders.orphans(&BTreeSet::new()), Ok(Vec::new()));
}

#[test]
fn a_row_must_declare_that_it_draws_nothing_and_must_mean_it() {
    let drawing = Case::new(("module", "case"), Host::Bar, nothing);
    let empty = drawing.empty();
    let none = Size::new(0, 0);
    let some = Size::new(4, 4);
    assert!(drawing.declared(none).is_err());
    assert!(empty.declared(some).is_err());
    assert_eq!(empty.declared(none), Ok(()));
    assert_eq!(drawing.declared(some), Ok(()));
}

#[test]
fn an_unset_font_variable_fails_and_names_it() {
    let message = font_dir(None).expect_err("unset");
    assert!(message.contains("CRANKY_GOLDEN_FONT_DIR"), "{message}");
}
