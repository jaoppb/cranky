use super::*;
use crate::shared::assets::AssetOrigin;
use crate::test_utils::TestHome;
use std::path::{Path, PathBuf};

/// Writes `source` as `file` in `dir`, creating it.
fn write(dir: &Path, file: &str, source: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(file), source).unwrap();
}

fn user(home: &TestHome, kind: &str) -> PathBuf {
    home.config_dir().as_path().join(kind)
}

fn assets(home: &TestHome, kind: &str) -> PathBuf {
    home.assets_path().join(kind)
}

#[test]
fn test_module_names_join_the_three_places_once_each_and_sorted() {
    let home = TestHome::new("assets-names");
    write(&user(&home, "modules"), "clock.rhai", "// user");
    write(&user(&home, "modules"), "mine.lua", "-- user");
    write(&assets(&home, "widgets"), "extra.lua", "-- assets");
    write(&assets(&home, "widgets"), "extra.rhai", "// assets");
    write(&assets(&home, "widgets"), "notes.txt", "not a module");

    let names: Vec<String> = module_names(&home.assets_env()).into_iter().collect();

    let embedded = [
        "bar",
        "calendar",
        "clock",
        "metrics",
        "mpris",
        "systray",
        "workspace",
    ];
    let mut expected: Vec<&str> = embedded.into_iter().chain(["extra", "mine"]).collect();
    expected.sort_unstable();
    assert_eq!(names, expected);
}

#[test]
fn test_module_names_ignore_the_assets_dir_unless_one_is_given() {
    let home = TestHome::new("assets-names-none");
    write(&assets(&home, "widgets"), "extra.lua", "-- assets");

    assert!(!module_names(&home.env()).contains("extra"));
}

#[test]
fn test_style_names_join_the_three_places_and_skip_other_files() {
    let home = TestHome::new("assets-style-names");
    write(&user(&home, "styles"), "mine.css", "/* user */");
    write(&user(&home, "styles"), "clock.css", "/* user */");
    write(&assets(&home, "styles"), "extra.css", "/* assets */");
    write(&assets(&home, "styles"), "readme.md", "not a sheet");

    let names = style_names(&home.assets_env());

    for expected in ["base", "clock", "mine", "extra"] {
        assert!(
            names.contains(expected),
            "{expected} missing from {names:?}"
        );
    }
    assert!(!names.contains("readme"), "{names:?}");
    assert_eq!(
        names.iter().filter(|name| *name == "clock").count(),
        1,
        "{names:?}"
    );
}

#[test]
fn test_a_missing_directory_adds_no_names() {
    let home = TestHome::new("assets-names-missing");

    assert_eq!(module_names(&home.assets_env()), module_names(&home.env()));
    assert_eq!(style_names(&home.assets_env()), style_names(&home.env()));
    assert!(module_names(&home.env()).contains("clock"));
    assert!(style_names(&home.env()).contains("base"));
}

#[test]
fn test_module_script_is_the_first_script_the_loader_tries() {
    let home = TestHome::new("assets-module-script");
    let env = home.assets_env();
    let (extension, asset) = module_script(&env, "clock").unwrap();
    assert_eq!(
        (extension.as_str(), asset.origin()),
        ("lua", &AssetOrigin::Embedded)
    );

    write(&user(&home, "modules"), "clock.rhai", "// user");
    let (extension, asset) = module_script(&env, "clock").unwrap();
    assert_eq!(extension, "rhai");
    assert_eq!(asset.source(), "// user");
    assert_eq!(module_script(&env, "nope"), None);
}
