use super::*;
use crate::app::cli::Format;
use crate::test_utils::TestHome;
use serde_json::Value;
use std::path::Path;

const BROKEN_SHEET: &str = "flex { color: red; } @import 'late.css';";
const BROKEN_RHAI: &str = "fn init( {";
const SHEET_LESS_MODULE: &str = "function init() end\nfunction refresh() end\n\
     function metadata() return { subscriptions = {}, styles = { \"nope\" } } end\n\
     function render(monitor) return ui.text(\"x\") end\n";

fn cli(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("cranky").chain(args.iter().copied())).unwrap()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn user_file(home: &TestHome, relative: &str) -> std::path::PathBuf {
    home.config_dir().as_path().join(relative)
}

fn report(home: &TestHome, args: &[&str]) -> Report {
    cli(args).check(home.fresh_env()).unwrap()
}

/// The `problems` array of the JSON document, after checking it has the stable shape.
fn problems(home: &TestHome, args: &[&str]) -> Vec<Value> {
    let document: Value = serde_json::from_str(&report(home, args).render(Format::Json)).unwrap();
    let problems = document["problems"].as_array().unwrap().clone();
    assert_eq!(document["ok"], problems.is_empty());
    for problem in &problems {
        let mut keys: Vec<&str> = problem
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["kind", "message", "path", "subject"]);
    }
    problems
}

fn subjects(problems: &[Value]) -> Vec<(&str, &str)> {
    problems
        .iter()
        .map(|problem| {
            (
                problem["kind"].as_str().unwrap(),
                problem["subject"].as_str().unwrap(),
            )
        })
        .collect()
}

#[test]
fn test_the_bundled_setup_is_valid() {
    let home = TestHome::new("check-valid");

    let report = report(&home, &[]);

    assert!(report.is_valid(), "{}", report.render(Format::Text));
    assert_eq!(report.render(Format::Text), "ok\n");
    assert_eq!(
        report.render(Format::Json),
        "{\"ok\":true,\"problems\":[]}\n"
    );
}

#[test]
fn test_a_broken_config_is_the_only_problem_reported() {
    let home = TestHome::new("check-config");
    let config = user_file(&home, "config.toml");
    write(&config, "this is = = not toml");
    write(&user_file(&home, "modules/clock.rhai"), BROKEN_RHAI);

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems), [("config", config.to_str().unwrap())]);
    assert_eq!(problems[0]["path"], config.to_str().unwrap());
}

#[test]
fn test_a_config_named_with_the_option_that_is_missing_is_a_problem() {
    let home = TestHome::new("check-missing-config");
    let missing = home.path().join("nowhere.toml");

    let problems = problems(&home, &["--config", missing.to_str().unwrap()]);

    assert_eq!(subjects(&problems), [("config", missing.to_str().unwrap())]);
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap()
            .contains("does not exist")
    );
}

#[test]
fn test_the_config_option_picks_the_file_checked() {
    let home = TestHome::new("check-config-option");
    write(&user_file(&home, "config.toml"), "broken = = =");
    let other = home.path().join("other.toml");
    write(&other, "[render]\nmode = \"immediate\"\nfps_limit = 30\n");

    assert!(report(&home, &["--config", other.to_str().unwrap()]).is_valid());
    assert!(!report(&home, &[]).is_valid());
}

#[test]
fn test_an_assets_dir_that_is_not_a_directory_is_an_error() {
    let home = TestHome::new("check-assets-dir");

    let result = cli(&["--assets-dir", "/nonexistent/assets"]).check(home.fresh_env());

    assert!(matches!(result, Err(CliError::AssetsDir(_))));
}

#[test]
fn test_a_broken_lua_script_is_reported_with_its_file() {
    let home = TestHome::new("check-lua");
    let script = user_file(&home, "modules/clock.lua");
    write(&script, "this is not lua (");

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems), [("module", "clock")]);
    assert_eq!(problems[0]["path"], script.to_str().unwrap());
}

#[test]
fn test_a_broken_rhai_script_is_reported_although_a_builtin_would_load() {
    let home = TestHome::new("check-rhai");
    let script = user_file(&home, "modules/clock.rhai");
    write(&script, BROKEN_RHAI);

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems), [("module", "clock")]);
    assert_eq!(problems[0]["path"], script.to_str().unwrap());
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap()
            .starts_with("rhai script")
    );
}

#[test]
fn test_a_script_of_an_engine_the_module_does_not_pin_is_not_checked() {
    let home = TestHome::new("check-pinned");
    write(&user_file(&home, "modules/clock.rhai"), BROKEN_RHAI);
    write(
        &user_file(&home, "config.toml"),
        "[root]\ncenter = [\"clock\"]\n[modules.clock]\nengine = \"lua\"\n",
    );

    assert!(report(&home, &[]).is_valid());
}

#[test]
fn test_a_module_without_a_script_and_an_unknown_engine_are_problems() {
    let home = TestHome::new("check-not-found");
    write(
        &user_file(&home, "config.toml"),
        "[root]\nleft = [\"ghost\"]\n[modules.clock]\nengine = \"cobol\"\n",
    );

    let problems = problems(&home, &[]);

    assert_eq!(
        subjects(&problems),
        [("module", "clock"), ("module", "ghost")]
    );
    assert_eq!(problems[1]["message"], "no script found");
}

#[test]
fn test_a_disabled_module_is_not_checked() {
    let home = TestHome::new("check-disabled");
    write(&user_file(&home, "modules/ghost.rhai"), BROKEN_RHAI);
    let config = user_file(&home, "config.toml");

    write(&config, "[modules.ghost]\nenable = true\n");
    assert_eq!(report(&home, &[]).problem_count(), 1);

    write(&config, "[modules.ghost]\nenable = false\n");
    assert!(report(&home, &[]).is_valid());
}

#[test]
fn test_a_broken_style_sheet_is_reported_with_its_file() {
    let home = TestHome::new("check-style");
    let sheet = user_file(&home, "styles/base.css");
    write(&sheet, BROKEN_SHEET);

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems), [("style", "base")]);
    assert_eq!(problems[0]["path"], sheet.to_str().unwrap());
}

#[test]
fn test_a_declared_style_sheet_that_does_not_exist_names_its_module() {
    let home = TestHome::new("check-sheet-missing");
    write(&user_file(&home, "modules/mine.lua"), SHEET_LESS_MODULE);
    write(
        &user_file(&home, "config.toml"),
        "[root]\nleft = [\"mine\"]\n",
    );

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems), [("style", "nope")]);
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap()
            .ends_with("declared by mine")
    );
}

#[test]
fn test_every_problem_is_reported_not_just_the_first() {
    let home = TestHome::new("check-all");
    write(&user_file(&home, "modules/clock.rhai"), BROKEN_RHAI);
    write(
        &user_file(&home, "modules/workspace.lua"),
        "this is not lua (",
    );
    write(&user_file(&home, "styles/base.css"), BROKEN_SHEET);

    let report = report(&home, &[]);

    assert_eq!(report.problem_count(), 3);
    let text = report.render(Format::Text);
    assert_eq!(text.lines().count(), 3, "{text}");
    assert!(text.lines().all(|line| line.contains(": ")), "{text}");
    assert!(text.contains("module clock: rhai script"), "{text}");
    assert!(text.contains("module workspace: "), "{text}");
    assert!(text.contains("style base: "), "{text}");
}
