use super::*;
use cranky_test_utils::TestHome;
use serde_json::Value;
use std::path::Path;

fn cli(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("cranky").chain(args.iter().copied())).unwrap()
}

fn run(home: &TestHome, args: &[&str], inspect: Inspect) -> String {
    render(&cli(args), home.fresh_env(), inspect).unwrap()
}

fn json(home: &TestHome, args: &[&str], inspect: Inspect) -> Value {
    serde_json::from_str(&run(home, args, inspect)).unwrap()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn entry<'doc>(document: &'doc Value, key: &str, name: &str) -> &'doc Value {
    document[key]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == name)
        .unwrap_or_else(|| panic!("{name} not in {document}"))
}

#[test]
fn test_a_user_override_shadows_the_builtin_in_the_module_list() {
    let home = TestHome::new("inspect-shadow");
    let script = home.config_dir().as_path().join("modules/clock.rhai");
    write(&script, "// mine");

    let document = json(&home, &[], Inspect::ModuleList(Format::Json));

    let clock = entry(&document, "modules", "clock");
    assert_eq!(clock["engine"], "rhai");
    assert_eq!(clock["origin"], "user");
    assert_eq!(clock["path"], script.to_str().unwrap());
    let bar = entry(&document, "modules", "bar");
    assert_eq!(
        (&bar["engine"], &bar["origin"], &bar["path"]),
        (&Value::from("lua"), &Value::from("embedded"), &Value::Null)
    );
}

#[test]
fn test_the_module_list_reports_each_origin_and_user_only_modules() {
    let home = TestHome::new("inspect-origins");
    let assets = home.assets_path();
    write(&assets.join("modules/extra.lua"), "-- assets");
    write(
        &home.config_dir().as_path().join("modules/mine.lua"),
        "-- user",
    );
    let assets_arg = assets.to_str().unwrap();

    let document = json(
        &home,
        &["--assets-dir", assets_arg],
        Inspect::ModuleList(Format::Json),
    );

    assert_eq!(entry(&document, "modules", "extra")["origin"], "assets_dir");
    assert_eq!(
        entry(&document, "modules", "extra")["path"],
        assets.join("modules/extra.lua").to_str().unwrap()
    );
    assert_eq!(entry(&document, "modules", "mine")["origin"], "user");
    assert_eq!(entry(&document, "modules", "clock")["origin"], "embedded");
}

#[test]
fn test_the_module_list_is_sorted_and_names_each_module_once() {
    let home = TestHome::new("inspect-sorted");
    write(
        &home.config_dir().as_path().join("modules/clock.rhai"),
        "// mine",
    );
    write(
        &home.config_dir().as_path().join("modules/aaa.lua"),
        "-- mine",
    );

    let document = json(&home, &[], Inspect::ModuleList(Format::Json));

    let names: Vec<&str> = document["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(names, sorted);
    assert_eq!(names.first(), Some(&"aaa"));
}

#[test]
fn test_the_style_list_reports_the_winning_copy_without_an_engine() {
    let home = TestHome::new("inspect-styles");
    let sheet = home.config_dir().as_path().join("styles/clock.css");
    write(&sheet, "/* mine */");

    let document = json(&home, &[], Inspect::StyleList(Format::Json));

    let clock = entry(&document, "styles", "clock");
    assert_eq!(clock["origin"], "user");
    assert_eq!(clock["path"], sheet.to_str().unwrap());
    assert!(clock.get("engine").is_none(), "{clock}");
    assert_eq!(entry(&document, "styles", "base")["origin"], "embedded");
}

#[test]
fn test_the_text_lists_are_aligned_tables_with_a_header() {
    let home = TestHome::new("inspect-text");
    write(
        &home.config_dir().as_path().join("styles/clock.css"),
        "/* mine */",
    );

    let styles = run(&home, &[], Inspect::StyleList(Format::Text));

    let header: Vec<&str> = styles.lines().next().unwrap().split_whitespace().collect();
    assert_eq!(header, ["NAME", "ORIGIN", "PATH"]);
    let clock = styles
        .lines()
        .find(|line| line.starts_with("clock"))
        .unwrap();
    assert!(
        clock.contains("user") && clock.contains("clock.css"),
        "{clock}"
    );
    let base = styles
        .lines()
        .find(|line| line.starts_with("base"))
        .unwrap();
    assert!(base.ends_with("embedded  -"), "{base:?}");
    let column = |line: &str, word: &str| line.find(word).unwrap();
    assert_eq!(column(&styles, "ORIGIN"), column(base, "embedded"));
    assert_eq!(column(&styles, "ORIGIN"), column(clock, "user"));
}

#[test]
fn test_the_module_table_has_an_engine_column_and_no_trailing_blanks() {
    let home = TestHome::new("inspect-text-modules");

    let modules = run(&home, &[], Inspect::ModuleList(Format::Text));

    let header: Vec<&str> = modules.lines().next().unwrap().split_whitespace().collect();
    assert_eq!(header, ["NAME", "ENGINE", "ORIGIN", "PATH"]);
    assert!(
        modules.lines().all(|line| line == line.trim_end()),
        "{modules:?}"
    );
    assert!(modules.ends_with("\nresolution: layer-first, prefer lua\n"));
}

#[test]
fn test_paths_report_the_default_file_and_directory() {
    let home = TestHome::new("inspect-paths-default");

    let document = json(&home, &[], Inspect::ConfigPaths(Format::Json));

    let dir = home.config_dir().as_path().to_str().unwrap().to_owned();
    assert_eq!(document["config_file"]["origin"], "default");
    assert_eq!(
        document["config_file"]["path"],
        format!("{dir}/config.toml")
    );
    assert_eq!(document["config_file"]["exists"], false);
    assert_eq!(document["config_dir"]["origin"], "default");
    assert_eq!(document["config_dir"]["path"], dir.as_str());
}

#[test]
fn test_paths_report_no_assets_dir_as_unset_with_nulls() {
    let home = TestHome::new("inspect-paths-unset-json");

    let document = json(&home, &[], Inspect::ConfigPaths(Format::Json));

    assert_eq!(document["assets_dir"]["path"], Value::Null);
    assert_eq!(document["assets_dir"]["origin"], "unset");
    assert_eq!(document["assets_dir"]["exists"], Value::Null);
}

#[test]
fn test_paths_report_a_flag_for_the_file_and_the_assets_dir_and_whether_they_exist() {
    let home = TestHome::new("inspect-paths-flags");
    let config = home.path().join("dev.toml");
    write(&config, "");
    let missing = home.path().join("missing-assets");
    let args = [
        "--config",
        config.to_str().unwrap(),
        "--assets-dir",
        missing.to_str().unwrap(),
    ];

    let document = json(&home, &args, Inspect::ConfigPaths(Format::Json));

    assert_eq!(document["config_file"]["origin"], "flag");
    assert_eq!(document["config_file"]["exists"], true);
    assert_eq!(document["assets_dir"]["origin"], "flag");
    assert_eq!(document["assets_dir"]["path"], missing.to_str().unwrap());
    assert_eq!(document["assets_dir"]["exists"], false);
}

#[test]
fn test_paths_name_the_xdg_origin_of_a_config_dir_taken_from_the_variable() {
    let env = || {
        cranky_env::domain::AppEnvironment::new(
            cranky_env::domain::BaseDirectories::new(cranky_env::domain::XdgDirs::new(
                cranky_env::domain::XdgStateHome::new("/state".into()),
                cranky_env::domain::CrankyConfigDir::resolve(
                    Some("/etc/xdg"),
                    &cranky_env::domain::HomeDir::new("/home/x".into()),
                ),
                cranky_env::domain::XdgRuntimeDir::new("/run".into()),
            )),
            cranky_env::domain::RustLog::new(String::new()),
            None,
        )
    };

    let output = render(&cli(&[]), env(), Inspect::ConfigPaths(Format::Json)).unwrap();

    let document: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(document["config_dir"]["origin"], "xdg");
    assert_eq!(document["config_dir"]["path"], "/etc/xdg/cranky");
    assert_eq!(
        document["config_file"]["path"],
        "/etc/xdg/cranky/config.toml"
    );
}

#[test]
fn test_the_paths_text_names_each_origin_and_flags_missing_paths() {
    let home = TestHome::new("inspect-paths-text");
    let missing = home.path().join("nope");

    let text = run(
        &home,
        &["--assets-dir", missing.to_str().unwrap()],
        Inspect::ConfigPaths(Format::Text),
    );

    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(
        lines[0].starts_with("config file") && lines[0].ends_with("(default, missing)"),
        "{text}"
    );
    assert!(
        lines[1].starts_with("config dir") && lines[1].ends_with("(default, missing)"),
        "{text}"
    );
    assert!(
        lines[2].starts_with("assets dir") && lines[2].ends_with("(flag, missing)"),
        "{text}"
    );
    assert!(
        lines[3].starts_with("state dir") && lines[3].ends_with("(instance, missing)"),
        "{text}"
    );
}

#[test]
fn test_paths_report_the_state_dir_of_the_instance_without_creating_it() {
    let home = TestHome::new("inspect-paths-state");
    let state = home.path().join("state/cranky/dev");

    let document = json(
        &home,
        &["--instance", "dev"],
        Inspect::ConfigPaths(Format::Json),
    );

    assert_eq!(document["state_dir"]["path"], state.to_str().unwrap());
    assert_eq!(document["state_dir"]["origin"], "instance");
    assert_eq!(document["state_dir"]["exists"], false);
    assert!(!state.exists());
}

#[test]
fn test_an_unset_assets_dir_says_the_builtins_come_from_the_binary() {
    let home = TestHome::new("inspect-paths-unset");

    let text = run(&home, &[], Inspect::ConfigPaths(Format::Text));

    assert!(text.lines().nth(2).unwrap().contains("unset"), "{text}");
}

#[test]
fn test_a_missing_assets_dir_does_not_stop_the_lists() {
    let home = TestHome::new("inspect-lenient");
    let missing = home.path().join("nope");

    let document = json(
        &home,
        &["--assets-dir", missing.to_str().unwrap()],
        Inspect::ModuleList(Format::Json),
    );

    assert_eq!(entry(&document, "modules", "clock")["origin"], "embedded");
}

#[test]
fn test_paths_report_existing_directories_and_files_as_existing() {
    let home = TestHome::new("inspect-paths-exist");
    let assets = home.assets_path();
    std::fs::create_dir_all(&assets).unwrap();
    write(&home.config_dir().as_path().join("config.toml"), "");
    std::fs::create_dir_all(home.path().join("state/cranky/default")).unwrap();
    let args = ["--assets-dir", assets.to_str().unwrap()];

    let document = json(&home, &args, Inspect::ConfigPaths(Format::Json));

    for key in ["config_file", "config_dir", "assets_dir", "state_dir"] {
        assert_eq!(document[key]["exists"], true, "{key}");
    }
    let text = run(&home, &args, Inspect::ConfigPaths(Format::Text));
    assert!(!text.contains("missing"), "{text}");
    assert!(text.lines().nth(2).unwrap().ends_with("(flag)"), "{text}");
}

/// Writes `config.toml` into `home`'s config directory.
fn write_config(home: &TestHome, text: &str) {
    write(&home.config_dir().as_path().join("config.toml"), text);
}

/// A home where `clock` is a Rhai script of the user and a Lua one of the assets directory.
fn clock_in_two_places(home: &TestHome) -> String {
    let assets = home.assets_path();
    write(&assets.join("modules/clock.lua"), "-- assets");
    write(
        &home.config_dir().as_path().join("modules/clock.rhai"),
        "// mine",
    );
    assets.to_str().unwrap().to_owned()
}

#[test]
fn test_the_module_list_reports_layer_first_by_default() {
    let home = TestHome::new("inspect-resolution-default");
    let assets = clock_in_two_places(&home);
    let args = ["--assets-dir", assets.as_str()];

    let document = json(&home, &args, Inspect::ModuleList(Format::Json));

    assert_eq!(document["resolution"]["order"], "layer-first");
    assert_eq!(document["resolution"]["prefer_engine"], "lua");
    assert_eq!(entry(&document, "modules", "clock")["origin"], "user");
    let text = run(&home, &args, Inspect::ModuleList(Format::Text));
    assert!(
        text.ends_with("\nresolution: layer-first, prefer lua\n"),
        "{text}"
    );
}

#[test]
fn test_the_module_list_follows_engine_first_and_the_preferred_engine() {
    let home = TestHome::new("inspect-resolution-engine-first");
    let assets = clock_in_two_places(&home);
    let args = ["--assets-dir", assets.as_str()];
    write_config(&home, "[resolution]\norder = \"engine-first\"\n");

    let document = json(&home, &args, Inspect::ModuleList(Format::Json));

    assert_eq!(document["resolution"]["order"], "engine-first");
    let clock = entry(&document, "modules", "clock");
    assert_eq!(
        (&clock["engine"], &clock["origin"]),
        (&Value::from("lua"), &Value::from("assets_dir"))
    );

    write_config(
        &home,
        "[resolution]\norder = \"engine-first\"\nprefer_engine = \"rhai\"\n",
    );
    let document = json(&home, &args, Inspect::ModuleList(Format::Json));
    assert_eq!(document["resolution"]["prefer_engine"], "rhai");
    let clock = entry(&document, "modules", "clock");
    assert_eq!(
        (&clock["engine"], &clock["origin"]),
        (&Value::from("rhai"), &Value::from("user"))
    );
}

#[test]
fn test_the_module_list_honours_a_pinned_engine_and_survives_a_broken_config() {
    let home = TestHome::new("inspect-resolution-pin");
    let assets = clock_in_two_places(&home);
    let args = ["--assets-dir", assets.as_str()];
    write_config(
        &home,
        "[resolution]\norder = \"engine-first\"\n[modules.clock]\nengine = \"rhai\"\n",
    );

    let document = json(&home, &args, Inspect::ModuleList(Format::Json));
    assert_eq!(entry(&document, "modules", "clock")["engine"], "rhai");

    write_config(&home, "[resolution]\norder = \"sideways\"\n");
    let document = json(&home, &args, Inspect::ModuleList(Format::Json));
    assert_eq!(document["resolution"]["order"], "layer-first");
}

#[test]
fn test_the_style_list_does_not_report_a_resolution() {
    let home = TestHome::new("inspect-resolution-styles");

    let document = json(&home, &[], Inspect::StyleList(Format::Json));

    assert!(document.get("resolution").is_none(), "{document}");
}

/// The engine and origin of every `lib list` entry called `name`.
fn libraries_called(document: &Value, name: &str) -> Vec<(Value, Value)> {
    document["libs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["name"] == name)
        .map(|entry| (entry["engine"].clone(), entry["origin"].clone()))
        .collect()
}

#[test]
fn test_lib_list_has_one_row_per_library_and_engine_with_the_copy_that_wins() {
    let home = TestHome::new("inspect-libs");
    let embedded = json(&home, &[], Inspect::LibList(Format::Json));
    let builtin = |engine: &str| (Value::from(engine), Value::from("embedded"));
    assert_eq!(
        libraries_called(&embedded, "options"),
        [builtin("lua"), builtin("rhai")]
    );

    write(&home.config_dir().lib_dir().join("options.rhai"), "// mine");
    let overridden = json(&home, &[], Inspect::LibList(Format::Json));

    assert_eq!(
        libraries_called(&overridden, "options"),
        [builtin("lua"), (Value::from("rhai"), Value::from("user"))]
    );
    let table = run(&home, &[], Inspect::LibList(Format::Text));
    let header: Vec<&str> = table.lines().next().unwrap().split_whitespace().collect();
    assert_eq!(header, ["NAME", "ENGINE", "ORIGIN", "PATH"]);
}

#[test]
fn test_the_image_list_reports_which_copy_each_name_comes_from() {
    let home = TestHome::new("inspect-images");
    let user = home.config_dir().images_dir();
    let assets = home.assets_path().join("images");
    write(&assets.join("cog.svg"), "<svg/>");
    write(&assets.join("gear.svg"), "<svg/>");
    write(&user.join("cog.svg"), "<svg/>");
    let dir = home.assets_path().to_str().unwrap().to_owned();

    let document = json(
        &home,
        &["--assets-dir", &dir, "image", "list", "--json"],
        Inspect::ImageList(Format::Json),
    );

    assert_eq!(document["images"].as_array().unwrap().len(), 3);
    assert_eq!(entry(&document, "images", "cog.svg")["origin"], "user");
    assert_eq!(
        entry(&document, "images", "cog-pressed.svg")["origin"],
        "embedded"
    );
    assert_eq!(
        entry(&document, "images", "gear.svg")["origin"],
        "assets_dir"
    );
}
