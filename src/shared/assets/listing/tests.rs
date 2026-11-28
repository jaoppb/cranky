use super::*;
use crate::test_utils::TestHome;
use std::path::{Path, PathBuf};

const EXT: [&str; 2] = ["lua", "rhai"];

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

    let names: Vec<String> = module_names(&home.assets_env(), &EXT).into_iter().collect();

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

    assert!(!module_names(&home.env(), &EXT).contains("extra"));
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

    assert_eq!(
        module_names(&home.assets_env(), &EXT),
        module_names(&home.env(), &EXT)
    );
    assert_eq!(style_names(&home.assets_env()), style_names(&home.env()));
    assert!(module_names(&home.env(), &EXT).contains("clock"));
    assert!(style_names(&home.env()).contains("base"));
}

#[test]
fn test_module_names_take_only_the_asked_extensions() {
    let home = TestHome::new("assets-names-ext");
    write(&user(&home, "modules"), "mine.rhai", "// user");
    write(&user(&home, "modules"), "other.lua", "-- user");

    let names = module_names(&home.env(), &["rhai"]);

    assert!(
        names.contains("mine") && names.contains("clock"),
        "{names:?}"
    );
    assert!(!names.contains("other"), "{names:?}");
}

#[test]
fn test_builtin_names_leave_out_the_users_own_files() {
    let home = TestHome::new("assets-builtin-names");
    write(&user(&home, "modules"), "mine.lua", "-- user");
    write(&user(&home, "styles"), "mine.css", "/* user */");
    write(&assets(&home, "widgets"), "extra.lua", "-- assets");
    write(&assets(&home, "styles"), "extra.css", "/* assets */");
    let env = home.assets_env();

    let modules = builtin_module_names(&env, &EXT);
    let styles = builtin_style_names(&env);

    assert!(modules.contains("clock") && modules.contains("extra"));
    assert!(styles.contains("base") && styles.contains("extra"));
    assert!(!modules.contains("mine") && !styles.contains("mine"));
}
