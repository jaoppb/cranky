//! A factory made from a font directory: what it loads, what it keeps when cloned and when
//! it is refused.
use super::super::canvas::{FontCache, FontDirError};
use super::super::paint::get_family;
use super::super::{PINNED_FONT_FAMILY, TinySkiaCanvasFactory};
use crate::ports::text::Font;
use cosmic_text::fontdb::{Family, Query, Source};
use cosmic_text::skrifa::{FontRef, MetadataProvider};
use cranky_test_utils::TestHome;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The directory of the pinned font, which the devShell and the Arch packages' `check()` set.
fn pinned_dir() -> PathBuf {
    PathBuf::from(
        std::env::var_os("CRANKY_GOLDEN_FONT_DIR")
            .expect("CRANKY_GOLDEN_FONT_DIR is not set: run the tests in `nix develop`"),
    )
}

/// The directory each face of `fonts` was read from is under `directory`, and there is one.
fn assert_loads_only(fonts: &FontCache, directory: &Path) {
    let faces: Vec<_> = fonts.font_system.db().faces().collect();
    assert!(!faces.is_empty());
    for face in faces {
        let Source::File(path) = &face.source else {
            panic!("a face that is not a file: {:?}", face.source);
        };
        assert!(path.starts_with(directory), "{}", path.display());
    }
}

#[test]
fn test_loads_the_fonts_of_the_directory_and_no_system_font() {
    let directory = pinned_dir();
    let factory = TinySkiaCanvasFactory::from_font_dir(&directory).unwrap();
    assert_loads_only(factory.fonts(), &directory);
    let database = factory.fonts().font_system.db();
    assert_eq!(database.family_name(&Family::Monospace), PINNED_FONT_FAMILY);
    assert_eq!(factory.fonts().font_system.locale(), "en-US");
}

#[test]
fn test_a_clone_keeps_the_font_source() {
    let directory = pinned_dir();
    let factory = TinySkiaCanvasFactory::from_font_dir(&directory).unwrap();
    let clone = factory.clone();
    assert_loads_only(clone.fonts(), &directory);
    let database = clone.fonts().font_system.db();
    assert_eq!(database.len(), factory.fonts().font_system.db().len());
    assert_eq!(database.family_name(&Family::Monospace), PINNED_FONT_FAMILY);
}

#[test]
fn test_refuses_a_directory_without_the_pinned_font() {
    let home = TestHome::new("canvas-fonts");
    let empty = home.config_dir().as_path().join("fonts");
    std::fs::create_dir_all(&empty).unwrap();
    for directory in [empty.clone(), empty.join("missing")] {
        let error = TinySkiaCanvasFactory::from_font_dir(&directory).unwrap_err();
        let FontDirError::MissingPinnedFont { directory: named } = &error;
        assert_eq!(named, &directory);
        assert!(error.to_string().contains(PINNED_FONT_FAMILY));
    }
}

/// Text whose sheets name no family is shaped with the default font, which names none either.
#[test]
fn test_text_without_a_family_is_generic_monospace() {
    let font = Font::fallback();
    assert_eq!(get_family(font.family().as_str()), Family::Monospace);
}

/// A character the font lacks would be drawn in whatever else the machine has, or as a box.
#[test]
fn test_the_pinned_font_has_every_character_the_built_in_scripts_print() {
    let factory = TinySkiaCanvasFactory::from_font_dir(&pinned_dir()).unwrap();
    let database = factory.fonts().font_system.db();
    let query = Query {
        families: &[Family::Name(PINNED_FONT_FAMILY)],
        ..Query::default()
    };
    let id = database.query(&query).unwrap();
    let missing = database.with_face_data(id, |data, index| {
        let charmap = FontRef::from_index(data, index).unwrap().charmap();
        script_characters()
            .into_iter()
            .filter(|&character| charmap.map(character).is_none())
            .collect::<String>()
    });
    assert_eq!(missing.as_deref(), Some(""));
}

/// The characters beyond ASCII in the built-in modules and their libraries.
fn script_characters() -> BTreeSet<char> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets");
    let characters: BTreeSet<char> = ["modules", "lib"]
        .iter()
        .flat_map(|folder| std::fs::read_dir(assets.join(folder)).unwrap())
        .flat_map(|entry| {
            let script = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            script
                .chars()
                .filter(|character| !character.is_ascii())
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(!characters.is_empty());
    characters
}
