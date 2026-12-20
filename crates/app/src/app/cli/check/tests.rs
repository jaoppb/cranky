use super::*;
use crate::app::cli::Format;
use cranky_test_utils::TestHome;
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

    assert_eq!(subjects(&problems), [("config", "config")]);
    assert_eq!(problems[0]["path"], config.to_str().unwrap());
}

#[test]
fn test_every_rule_the_bars_break_is_its_own_config_problem() {
    let home = TestHome::new("check-bar-rules");
    write(
        &user_file(&home, "config.toml"),
        "[bar.one]\nsize = 0\n[bar.two]\nkeyboard = \"exclusive\"\n",
    );

    let problems = problems(&home, &[]);

    assert_eq!(
        subjects(&problems),
        [("config", "config"), ("config", "config")]
    );
    let messages: Vec<&str> = problems
        .iter()
        .map(|problem| problem["message"].as_str().unwrap())
        .collect();
    assert!(messages[0].contains("bar \"one\": size must be at least 1 pixel"));
    assert!(messages[1].contains("bar \"two\": keyboard = \"exclusive\" needs \"escape\""));
}

#[test]
fn test_an_unknown_key_is_a_config_problem_with_its_full_path_and_the_modules_are_still_checked() {
    let home = TestHome::new("check-unknown-keys");
    let config = user_file(&home, "config.toml");
    write(
        &config,
        "[metrics]\ncpu_mode = \"x\"\n[modules.clock]\nformat = \"ok\"\n",
    );
    write(&user_file(&home, "modules/clock.rhai"), BROKEN_RHAI);

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems)[0], ("config", "config"));
    assert_eq!(problems[0]["message"], "unknown key `metrics.cpu_mode`");
    assert_eq!(problems[0]["path"], config.to_str().unwrap());
    assert!(problems.iter().any(|problem| problem["kind"] == "module"));
}

#[test]
fn test_keys_of_open_tables_are_not_problems() {
    let home = TestHome::new("check-open-tables");
    write(
        &user_file(&home, "config.toml"),
        "[modules.clock]\nformat = \"x\"\n[bar.main.options]\nfree = 1\n",
    );

    let report = report(&home, &[]);
    assert!(report.is_valid(), "{}", report.render(Format::Text));
}

#[test]
fn test_a_config_named_with_the_option_that_is_missing_is_a_problem() {
    let home = TestHome::new("check-missing-config");
    let missing = home.path().join("nowhere.toml");

    let problems = problems(&home, &["--config", missing.to_str().unwrap()]);

    assert_eq!(subjects(&problems), [("config", "config")]);
    assert_eq!(problems[0]["path"], missing.to_str().unwrap());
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
    write(
        &other,
        "[rendering]\nmode = \"immediate\"\nfps_limit = 30\n",
    );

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
        "[bar.main.options]\ncenter = [\"clock\"]\n[modules.clock]\nengine = \"lua\"\n",
    );

    assert!(report(&home, &[]).is_valid());
}

#[test]
fn test_a_module_without_a_script_and_an_unknown_engine_are_problems() {
    let home = TestHome::new("check-not-found");
    write(
        &user_file(&home, "config.toml"),
        "[bar.main.options]\nleft = [\"ghost\"]\n[modules.clock]\nengine = \"cobol\"\n",
    );

    let problems = problems(&home, &[]);

    assert_eq!(
        subjects(&problems),
        [("module", "ghost"), ("module", "clock")]
    );
    assert_eq!(problems[0]["message"], "no script found");
}

#[test]
fn test_a_module_only_one_content_rule_places_is_checked() {
    let home = TestHome::new("check-content-rule");
    write(
        &user_file(&home, "config.toml"),
        "[bar.main.options]\nleft = [\"clock\"]\n\
         [[bar.main.rule]]\nmonitors = [\"DP-1\"]\noptions = { left = [\"ghost\"] }\n",
    );

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems), [("module", "ghost")]);
    assert_eq!(problems[0]["message"], "no script found");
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
        "[bar.main.options]\nleft = [\"mine\"]\n",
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

const LUA_BAD_INIT: &str = "function init() error(\"boom\") end\n\
     function refresh() end\n\
     function metadata() return { subscriptions = {}, styles = { \"nope\" } } end\n\
     function render(monitor) return ui.text(\"x\") end\n";
const RHAI_BAD_INIT: &str = "fn init() { throw \"boom\"; }\nfn refresh() {}\n\
     fn metadata() { #{ subscriptions: [], styles: [\"nope\"] } }\n\
     fn render(monitor) { ui.text(\"x\") }\n";

#[test]
fn test_a_lua_script_that_loads_but_fails_in_init_is_a_problem() {
    let home = TestHome::new("check-init");
    let script = user_file(&home, "modules/mine.lua");
    write(&script, LUA_BAD_INIT);
    write(
        &user_file(&home, "config.toml"),
        "[bar.main.options]\nleft = [\"mine\"]\n",
    );

    let problems = problems(&home, &[]);

    // The sheet `nope` it declares is not read from a module that failed to initialise.
    assert_eq!(subjects(&problems), [("module", "mine")]);
    assert_eq!(problems[0]["path"], script.to_str().unwrap());
    assert!(problems[0]["message"].as_str().unwrap().contains("boom"));
}

#[test]
fn test_a_rhai_init_that_throws_is_not_a_problem_because_the_bar_ignores_it() {
    let home = TestHome::new("check-rhai-init");
    write(&user_file(&home, "modules/mine.rhai"), RHAI_BAD_INIT);
    write(
        &user_file(&home, "config.toml"),
        "[bar.main.options]\nleft = [\"mine\"]\n",
    );

    // Only the missing sheet it declares is found, as the bar's init() skips the error.
    assert_eq!(subjects(&problems(&home, &[])), [("style", "nope")]);
}

#[test]
fn test_a_declared_style_sheet_that_does_not_parse_names_its_module() {
    let home = TestHome::new("check-sheet-broken");
    write(&user_file(&home, "modules/mine.lua"), SHEET_LESS_MODULE);
    write(&user_file(&home, "styles/nope.css"), BROKEN_SHEET);
    write(
        &user_file(&home, "config.toml"),
        "[bar.main.options]\nleft = [\"mine\"]\n",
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
fn test_a_text_line_names_kind_subject_message_and_file_and_json_has_a_null_path() {
    let with_path =
        Problem::new(Kind::Module, "clock", "boom").in_file(Some("/x/clock.lua".into()));
    let without = Problem::new(Kind::Module, "ghost", "no script found");
    let report = Report::new(vec![with_path, without]);

    assert_eq!(
        report.render(Format::Text),
        "module clock: boom (/x/clock.lua)\nmodule ghost: no script found\n"
    );
    let json: Value = serde_json::from_str(&report.render(Format::Json)).unwrap();
    assert_eq!(json["problems"][0]["path"], "/x/clock.lua");
    assert_eq!(json["problems"][1]["path"], Value::Null);
}

#[test]
fn test_the_modules_checked_are_the_root_then_the_section_names_then_the_unplaced_enabled_ones() {
    let home = TestHome::new("check-configured");
    write(
        &user_file(&home, "config.toml"),
        "[bar.main]\nmodule = \"top\"\n[bar.main.options]\nleft = [\"zeta\", \"off\", \"beta\", \"zeta\"]\n\
         [modules.zeta]\nenable = true\n[modules.alpha]\nenable = true\n\
         [modules.off]\nenable = false\n[modules.top]\nenable = true\n",
    );
    let (config, _) = load_config(&home.fresh_env()).unwrap();

    let names: Vec<String> = modules::configured(&config)
        .iter()
        .map(|module| module.name().as_str().to_owned())
        .collect();

    assert_eq!(names, ["top", "zeta", "off", "beta", "alpha"]);
}

#[test]
fn test_a_root_table_is_a_config_problem_naming_the_migration() {
    let home = TestHome::new("check-root-removed");
    write(&user_file(&home, "config.toml"), "[root]\nheight = 40\n");

    let report = report(&home, &[]);

    assert!(!report.is_valid());
    let text = report.render(Format::Text);
    assert!(text.contains("[root] is no longer read"), "{text}");
    assert!(text.contains("cranky config migrate"), "{text}");
}
