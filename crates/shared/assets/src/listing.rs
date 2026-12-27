//! Which modules, libraries and style sheets exist.

use cranky_embedded::{libs, modules, styles};
use cranky_env::domain::AppEnvironment;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;

/// Every module name any of the three places holds a script with one of `extensions` for,
/// sorted.
#[must_use]
pub fn module_names(env: &AppEnvironment, extensions: &[&str]) -> BTreeSet<String> {
    let embedded = modules::file_names().map(OsString::from);
    let user = file_names_in(&env.config_dir().modules_dir());
    let assets = env
        .assets_dir()
        .map(|dir| file_names_in(&dir.modules_dir()));
    embedded
        .chain(user)
        .chain(assets.into_iter().flatten())
        .filter_map(|file| stem_with(&file, extensions))
        .collect()
}

/// Every library name any of the three places holds a file with one of `extensions` for,
/// sorted.
#[must_use]
pub fn library_names(env: &AppEnvironment, extensions: &[&str]) -> BTreeSet<String> {
    let user = file_names_in(&env.config_dir().lib_dir());
    let mut names = builtin_library_names(env, extensions);
    names.extend(user.filter_map(|file| stem_with(&file, extensions)));
    names
}

/// Every library name the binary or the assets directory holds a file with one of `extensions`
/// for, sorted: the libraries that can be ejected.
#[must_use]
pub fn builtin_library_names(env: &AppEnvironment, extensions: &[&str]) -> BTreeSet<String> {
    let embedded = libs::file_names().map(OsString::from);
    let assets = env.assets_dir().map(|dir| file_names_in(&dir.lib_dir()));
    embedded
        .chain(assets.into_iter().flatten())
        .filter_map(|file| stem_with(&file, extensions))
        .collect()
}

/// Every style sheet name any of the three places holds, sorted.
#[must_use]
pub fn style_names(env: &AppEnvironment) -> BTreeSet<String> {
    let embedded = styles::names().map(str::to_owned);
    let user = file_names_in(&env.config_dir().styles_dir());
    let assets = env.assets_dir().map(|dir| file_names_in(&dir.styles_dir()));
    let files = user.chain(assets.into_iter().flatten());
    files
        .filter_map(|file| stem_with(&file, &["css"]))
        .chain(embedded)
        .collect()
}

/// Every module name the binary or the assets directory holds a script with one of `extensions`
/// for, sorted: the modules that can be ejected, since the user's own files are not builtins.
#[must_use]
pub fn builtin_module_names(env: &AppEnvironment, extensions: &[&str]) -> BTreeSet<String> {
    let embedded = modules::file_names().map(OsString::from);
    let assets = env
        .assets_dir()
        .map(|dir| file_names_in(&dir.modules_dir()));
    embedded
        .chain(assets.into_iter().flatten())
        .filter_map(|file| stem_with(&file, extensions))
        .collect()
}

/// Every style sheet name the binary or the assets directory holds, sorted.
#[must_use]
pub fn builtin_style_names(env: &AppEnvironment) -> BTreeSet<String> {
    let assets = env.assets_dir().map(|dir| file_names_in(&dir.styles_dir()));
    assets
        .into_iter()
        .flatten()
        .filter_map(|file| stem_with(&file, &["css"]))
        .chain(styles::names().map(str::to_owned))
        .collect()
}

/// The names of the entries of `dir`; none when it cannot be read.
fn file_names_in(dir: &Path) -> impl Iterator<Item = OsString> + use<> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.file_name()))
}

/// The part of `file` before its extension, when that is one of `extensions`.
fn stem_with(file: &std::ffi::OsStr, extensions: &[&str]) -> Option<String> {
    let path = Path::new(file);
    if !extensions.contains(&path.extension()?.to_str()?) {
        return None;
    }
    Some(path.file_stem()?.to_str()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::TestHome;
    use std::path::{Path, PathBuf};

    const EXT: [&str; 2] = ["lua", "rhai"];

    /// Every builtin module, sorted.
    const EMBEDDED: [&str; 19] = [
        "bar",
        "battery",
        "brightness",
        "calendar",
        "clock",
        "drawer_toggle",
        "metrics",
        "metrics_card",
        "metrics_popup",
        "mpris",
        "mpris_card",
        "mpris_popup",
        "notification_toasts",
        "notifications",
        "notifications_list",
        "quick_actions",
        "systray",
        "volume",
        "workspace",
    ];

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
        write(&assets(&home, "modules"), "extra.lua", "-- assets");
        write(&assets(&home, "modules"), "extra.rhai", "// assets");
        write(&assets(&home, "modules"), "notes.txt", "not a module");

        let names: Vec<String> = module_names(&home.assets_env(), &EXT).into_iter().collect();

        let mut expected: Vec<&str> = EMBEDDED.into_iter().chain(["extra", "mine"]).collect();
        expected.sort_unstable();
        assert_eq!(names, expected);
    }

    #[test]
    fn test_module_names_ignore_the_assets_dir_unless_one_is_given() {
        let home = TestHome::new("assets-names-none");
        write(&assets(&home, "modules"), "extra.lua", "-- assets");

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
    fn test_library_names_join_the_three_places_once_each_and_sorted() {
        let home = TestHome::new("assets-lib-names");
        write(&user(&home, "lib"), "options.rhai", "// user");
        write(&user(&home, "lib"), "mine.lua", "-- user");
        write(&assets(&home, "lib"), "extra.lua", "-- assets");
        write(&assets(&home, "lib"), "notes.txt", "not a library");
        let env = home.assets_env();

        let all: Vec<String> = library_names(&env, &EXT).into_iter().collect();
        let builtin: Vec<String> = builtin_library_names(&env, &EXT).into_iter().collect();

        assert_eq!(
            all,
            [
                "entry", "extra", "icons", "mine", "options", "parts", "sliders", "when"
            ]
        );
        assert_eq!(
            builtin,
            [
                "entry", "extra", "icons", "options", "parts", "sliders", "when"
            ]
        );
    }

    #[test]
    fn test_builtin_names_leave_out_the_users_own_files() {
        let home = TestHome::new("assets-builtin-names");
        write(&user(&home, "modules"), "mine.lua", "-- user");
        write(&user(&home, "styles"), "mine.css", "/* user */");
        write(&assets(&home, "modules"), "extra.lua", "-- assets");
        write(&assets(&home, "styles"), "extra.css", "/* assets */");
        let env = home.assets_env();

        let modules = builtin_module_names(&env, &EXT);
        let styles = builtin_style_names(&env);

        assert!(modules.contains("clock") && modules.contains("extra"));
        assert!(styles.contains("base") && styles.contains("extra"));
        assert!(!modules.contains("mine") && !styles.contains("mine"));
    }
}
