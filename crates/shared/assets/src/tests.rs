use super::*;
use cranky_test_utils::TestHome;
use std::fs;
use std::path::Path;

/// Writes `source` as `file` in `dir`, creating it.
fn write(dir: &Path, file: &str, source: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(file), source).unwrap();
}

fn user(home: &TestHome, kind: &str) -> std::path::PathBuf {
    home.config_dir().as_path().join(kind)
}

fn assets(home: &TestHome, kind: &str) -> std::path::PathBuf {
    home.assets_path().join(kind)
}

/// The sources of the scripts of `clock` that exist for `extensions`, best first, with where
/// each came from.
fn scripts(
    env: &cranky_env::domain::AppEnvironment,
    extensions: &[&str],
) -> Vec<(String, &'static str, String)> {
    ordered_scripts(env, extensions, ScriptOrder::LayerFirst)
}

fn ordered_scripts(
    env: &cranky_env::domain::AppEnvironment,
    extensions: &[&str],
    order: ScriptOrder,
) -> Vec<(String, &'static str, String)> {
    module_scripts(env, "clock", Candidates::new(extensions, order))
        .map(|script| {
            (
                script.extension().to_owned(),
                script.asset().origin().label(),
                script.asset().source().to_owned(),
            )
        })
        .collect()
}

#[test]
fn test_a_stylesheet_comes_from_the_user_then_the_assets_dir_then_the_binary() {
    let home = TestHome::new("assets-style");
    let env = home.assets_env();
    let embedded = cranky_embedded::styles::source("clock").unwrap();
    let found = stylesheet(&env, "clock").unwrap();
    assert_eq!(found.origin(), &AssetOrigin::Embedded);
    assert_eq!(found.source(), embedded);

    write(&assets(&home, "styles"), "clock.css", "/* assets */");
    let found = stylesheet(&env, "clock").unwrap();
    assert_eq!(
        found.origin(),
        &AssetOrigin::AssetsDir(assets(&home, "styles").join("clock.css"))
    );
    assert_eq!(found.source(), "/* assets */");

    write(&user(&home, "styles"), "clock.css", "/* user */");
    let found = stylesheet(&env, "clock").unwrap();
    assert_eq!(
        found.origin(),
        &AssetOrigin::User(user(&home, "styles").join("clock.css"))
    );
    assert_eq!(found.source(), "/* user */");
}

#[test]
fn test_without_an_assets_dir_the_user_still_beats_the_binary_and_the_assets_are_ignored() {
    let home = TestHome::new("assets-style-none");
    write(&assets(&home, "styles"), "clock.css", "/* assets */");
    let found = stylesheet(&home.env(), "clock").unwrap();
    assert_eq!(found.origin(), &AssetOrigin::Embedded);

    write(&user(&home, "styles"), "clock.css", "/* user */");
    assert_eq!(
        stylesheet(&home.env(), "clock").unwrap().source(),
        "/* user */"
    );
}

#[test]
fn test_a_missing_assets_subdirectory_falls_back_to_the_binary() {
    let home = TestHome::new("assets-style-partial");
    write(&assets(&home, "widgets"), "clock.lua", "-- assets");

    let found = stylesheet(&home.assets_env(), "clock").unwrap();

    assert_eq!(found.origin(), &AssetOrigin::Embedded);
}

#[test]
fn test_a_stylesheet_nobody_has_is_none() {
    let home = TestHome::new("assets-style-missing");
    assert_eq!(stylesheet(&home.assets_env(), "nope"), None);
}

#[test]
fn test_module_scripts_list_every_place_before_the_next_with_each_places_engines_in_order() {
    let home = TestHome::new("assets-module");
    let env = home.assets_env();
    write(&user(&home, "modules"), "clock.rhai", "// user rhai");
    write(&assets(&home, "widgets"), "clock.lua", "-- assets lua");
    write(&assets(&home, "widgets"), "clock.rhai", "// assets rhai");

    let found: Vec<_> = scripts(&env, &["lua", "rhai"])
        .into_iter()
        .map(|(extension, label, _)| (extension, label))
        .collect();

    assert_eq!(
        found,
        [
            ("rhai".to_owned(), "user_config"),
            ("lua".to_owned(), "assets_dir"),
            ("rhai".to_owned(), "assets_dir"),
            ("lua".to_owned(), "embedded_builtin"),
            ("rhai".to_owned(), "embedded_builtin"),
        ]
    );
}

#[test]
fn test_module_scripts_carry_the_source_of_their_place() {
    let home = TestHome::new("assets-module-source");
    write(&assets(&home, "widgets"), "clock.lua", "-- assets lua");

    let found = scripts(&home.assets_env(), &["lua"]);

    assert_eq!(found[0].2, "-- assets lua");
    assert_eq!(
        found[1].2,
        cranky_embedded::modules::source("clock", "lua").unwrap()
    );
}

#[test]
fn test_only_the_asked_extensions_are_looked_up() {
    let home = TestHome::new("assets-module-ext");
    write(&assets(&home, "widgets"), "clock.rhai", "// assets rhai");

    let found = scripts(&home.assets_env(), &["lua"]);

    assert!(found.iter().all(|(extension, _, _)| extension == "lua"));
}

#[test]
fn test_origins_expose_their_path_and_label() {
    let path = std::path::PathBuf::from("/a/clock.css");
    assert_eq!(AssetOrigin::AssetsDir(path.clone()).label(), "assets_dir");
    assert_eq!(AssetOrigin::User(path.clone()).path(), Some(path.as_path()));
    assert_eq!(AssetOrigin::Embedded.path(), None);
}

#[test]
fn test_the_builtin_lookups_skip_the_user_copy() {
    let home = TestHome::new("assets-builtin");
    write(&user(&home, "modules"), "clock.lua", "-- user");
    write(&user(&home, "styles"), "clock.css", "/* user */");
    let env = home.assets_env();

    let script = builtin_script(&env, "clock", "lua").unwrap();
    let style = builtin_stylesheet(&env, "clock").unwrap();

    assert_eq!(script.origin(), &AssetOrigin::Embedded);
    assert_eq!(style.origin(), &AssetOrigin::Embedded);
    assert!(!script.source().contains("-- user"));
}

#[test]
fn test_the_builtin_lookups_prefer_the_assets_dir_and_ignore_user_only_files() {
    let home = TestHome::new("assets-builtin-dir");
    write(&assets(&home, "widgets"), "clock.lua", "-- assets");
    write(&assets(&home, "styles"), "clock.css", "/* assets */");
    write(&user(&home, "modules"), "mine.lua", "-- user");
    let env = home.assets_env();

    assert_eq!(
        builtin_script(&env, "clock", "lua").unwrap().source(),
        "-- assets"
    );
    assert_eq!(
        builtin_stylesheet(&env, "clock").unwrap().source(),
        "/* assets */"
    );
    assert!(builtin_script(&env, "mine", "lua").is_none());
    assert!(builtin_stylesheet(&env, "nope").is_none());
}

/// The (extension, place) of every `clock` script, engine first, for `extensions`.
fn engine_first(home: &TestHome, extensions: &[&str]) -> Vec<(String, &'static str)> {
    write(&user(home, "modules"), "clock.rhai", "// user rhai");
    write(&assets(home, "widgets"), "clock.lua", "-- assets lua");
    write(&assets(home, "widgets"), "clock.rhai", "// assets rhai");
    ordered_scripts(&home.assets_env(), extensions, ScriptOrder::EngineFirst)
        .into_iter()
        .map(|(extension, label, _)| (extension, label))
        .collect()
}

#[test]
fn test_engine_first_lists_every_place_of_the_leading_engine_before_the_other() {
    let home = TestHome::new("assets-module-engine-first-lua");

    assert_eq!(
        engine_first(&home, &["lua", "rhai"]),
        [
            ("lua".to_owned(), "assets_dir"),
            ("lua".to_owned(), "embedded_builtin"),
            ("rhai".to_owned(), "user_config"),
            ("rhai".to_owned(), "assets_dir"),
            ("rhai".to_owned(), "embedded_builtin"),
        ]
    );
}

#[test]
fn test_engine_first_follows_the_engine_order_it_is_given() {
    let home = TestHome::new("assets-module-engine-first-rhai");

    assert_eq!(
        engine_first(&home, &["rhai", "lua"]),
        [
            ("rhai".to_owned(), "user_config"),
            ("rhai".to_owned(), "assets_dir"),
            ("rhai".to_owned(), "embedded_builtin"),
            ("lua".to_owned(), "assets_dir"),
            ("lua".to_owned(), "embedded_builtin"),
        ]
    );
}

#[test]
fn test_layer_first_follows_the_given_engine_preference_within_a_place() {
    let home = TestHome::new("assets-module-prefer");
    let env = home.assets_env();
    write(&assets(&home, "widgets"), "clock.lua", "-- assets lua");
    write(&assets(&home, "widgets"), "clock.rhai", "// assets rhai");

    let first = ordered_scripts(&env, &["rhai", "lua"], ScriptOrder::LayerFirst);

    assert_eq!(first[0].0, "rhai");
    assert_eq!(first[0].1, "assets_dir");
    assert_eq!(first[1].0, "lua");
    assert_eq!(first[1].1, "assets_dir");
}

#[test]
fn test_a_library_comes_from_the_user_then_the_assets_dir_then_the_binary() {
    let home = TestHome::new("assets-library");
    let env = home.assets_env();
    let found = library(&env, "options", "lua").unwrap();
    assert_eq!(found.origin(), &AssetOrigin::Embedded);

    write(&assets(&home, "lib"), "options.lua", "-- assets");
    assert_eq!(
        library(&env, "options", "lua").unwrap().source(),
        "-- assets"
    );

    write(&user(&home, "lib"), "options.lua", "-- user");
    let found = library(&env, "options", "lua").unwrap();
    assert_eq!(
        found.origin(),
        &AssetOrigin::User(user(&home, "lib").join("options.lua"))
    );
    assert_eq!(found.source(), "-- user");
    let builtin = builtin_library(&env, "options", "lua").unwrap();
    assert_eq!(builtin.source(), "-- assets");
}

#[test]
fn test_a_library_answers_only_for_its_own_extension() {
    let home = TestHome::new("assets-library-extension");
    write(&user(&home, "lib"), "mine.lua", "-- user");

    assert!(library(&home.env(), "mine", "lua").is_some());
    assert!(library(&home.env(), "mine", "rhai").is_none());
}
