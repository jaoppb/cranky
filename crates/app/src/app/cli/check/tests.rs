use super::*;
use crate::app::cli::Format;
use cranky_test_utils::TestHome;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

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
    report_with(home, args, not_read())
}

/// The report of a check that found the outputs `outputs`, so no test asks the developer's
/// compositor.
fn report_with(home: &TestHome, args: &[&str], outputs: Outputs) -> Report {
    run_reading(&cli(args), home.fresh_env(), || outputs).unwrap()
}

fn not_read() -> Outputs {
    Outputs::NotRead("no Wayland display".to_owned())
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
        "{\"ok\":true,\"outputs\":null,\"problems\":[]}\n"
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

    assert_eq!(subjects(&problems), [("module", "main[1]/ghost")]);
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

/// For each engine, a library that declares the missing sheet `nope` and a module importing it.
const MISSING_LIBRARY_SHEET: [(&str, &str, &str); 2] = [
    (
        "lua",
        "local words = {}\n\
         function words.metadata() return { styles = { \"nope\" } } end\n\
         return words\n",
        "local words = require(\"words\")\n\
         function init() end\nfunction refresh() end\n\
         function metadata() return { subscriptions = {} } end\n\
         function render(monitor) return ui.text(\"x\") end\n",
    ),
    (
        "rhai",
        "fn metadata() { #{ styles: [\"nope\"] } }\n",
        "import \"words\" as words;\n\
         fn init() {}\nfn refresh() {}\n\
         fn metadata() { #{ subscriptions: [] } }\n\
         fn render(monitor) { ui.text(\"x\") }\n",
    ),
];

#[test]
fn test_a_missing_sheet_of_a_library_names_the_library() {
    for (engine, library, module) in MISSING_LIBRARY_SHEET {
        let home = TestHome::new(&format!("check-library-sheet-{engine}"));
        write(&user_file(&home, &format!("lib/words.{engine}")), library);
        write(&user_file(&home, &format!("modules/mine.{engine}")), module);
        let config = "[bar.main.options]\nleft = [\"mine\"]\n";
        write(&user_file(&home, "config.toml"), config);
        // The module lists no sheet, so it gets the one named after it.
        write(&user_file(&home, "styles/mine.css"), "");

        let problems = problems(&home, &[]);

        assert_eq!(subjects(&problems), [("style", "nope")], "{engine}");
        let message = problems[0]["message"].as_str().unwrap();
        let expected = "declared by the `words` library";
        assert!(message.ends_with(expected), "{engine}: {message}");
    }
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
fn test_a_rhai_init_that_throws_is_a_problem_as_in_lua() {
    let home = TestHome::new("check-rhai-init");
    write(&user_file(&home, "modules/mine.rhai"), RHAI_BAD_INIT);
    write(
        &user_file(&home, "config.toml"),
        "[bar.main.options]\nleft = [\"mine\"]\n",
    );

    // The sheet `nope` it declares is not read from a module that failed to initialise.
    assert_eq!(subjects(&problems(&home, &[])), [("module", "mine")]);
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

    let names: Vec<String> = modules::configured(&config, None)
        .iter()
        .map(|placed| placed.subject().to_owned())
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

/// `ghost` fails in `init()` only when it is given both `a` and `b`, which happens where rules 1
/// and 3 match without rule 2: rule 1 (`DP-*`) sets `a`, rule 2 (`eDP-1`) clears it and rule 3
/// (`DP-1`) sets `b` and places it. A slot list comes from one rule, so a combination can only
/// differ in how a module is configured.
const ONLY_COMBINED: &str = "[[surface.main.rule]]\nmonitors = [\"DP-*\"]\nmodules = { ghost = { a = true } }\n\
     [[surface.main.rule]]\nmonitors = [\"eDP-1\"]\nmodules = { ghost = { a = false } }\n\
     [[surface.main.rule]]\nmonitors = [\"DP-1\"]\nmodules = { ghost = { b = true } }\noptions = { right = [\"ghost\"] }\n";
const GHOST_LUA: &str = "function init() local set = config.module or config.options or {}\n\
     if set.a and set.b then error(\"both\") end end\n\
     function refresh() end\n\
     function metadata() return { subscriptions = {}, styles = {} } end\n\
     function render(monitor) return ui.text(\"x\") end\n";

/// The subjects of the problems of `report`.
fn reported(report: &Report) -> Vec<String> {
    document(report)["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| problem["subject"].as_str().unwrap().to_owned())
        .collect()
}

fn connected(names: &[&str]) -> Outputs {
    Outputs::Read(names.iter().map(|name| (*name).to_owned()).collect())
}

fn config_home(name: &str, config: &str) -> TestHome {
    let home = TestHome::new(name);
    write(&user_file(&home, "config.toml"), config);
    write(&user_file(&home, "modules/ghost.lua"), GHOST_LUA);
    write(
        &user_file(&home, "styles/ghost.css"),
        ".root { color: red; }",
    );
    home
}

fn document(report: &Report) -> Value {
    serde_json::from_str(&report.render(Format::Json)).unwrap()
}

#[test]
fn test_a_module_only_the_content_of_a_connected_output_runs_is_reported_with_its_variant() {
    let home = config_home("check-connected", ONLY_COMBINED);

    let report = report_with(&home, &[], connected(&["DP-1", "eDP-1"]));

    assert_eq!(reported(&report), ["main[1,3]/ghost"]);
    assert_eq!(
        document(&report)["outputs"],
        serde_json::json!(["DP-1", "eDP-1"])
    );
}

#[test]
fn test_without_outputs_the_combination_is_not_checked_and_the_note_says_so() {
    let home = config_home("check-not-read", ONLY_COMBINED);

    let report = report(&home, &[]);

    assert!(report.is_valid(), "{}", report.render(Format::Text));
    assert_eq!(
        report.render(Format::Text),
        "ok\nnote: outputs not read (no Wayland display); \
         checked each content rule alone and all together\n"
    );
    assert_eq!(document(&report)["outputs"], Value::Null);
}

#[test]
fn test_the_note_follows_the_problems_and_leaves_the_result_as_it_was() {
    let home = config_home("check-note-after", ONLY_COMBINED);
    write(&user_file(&home, "modules/ghost.rhai"), BROKEN_RHAI);

    let report = report(&home, &[]);

    assert!(!report.is_valid());
    let text = report.render(Format::Text);
    assert!(
        text.lines()
            .last()
            .unwrap()
            .starts_with("note: outputs not read"),
        "{text}"
    );
}

#[test]
fn test_a_config_without_content_rules_prints_no_note() {
    let home = TestHome::new("check-no-rules");

    assert_eq!(report(&home, &[]).render(Format::Text), "ok\n");
}

#[test]
fn test_no_connected_output_is_an_empty_list_and_no_note() {
    let home = config_home("check-none-connected", ONLY_COMBINED);

    let report = report_with(&home, &[], connected(&[]));

    assert_eq!(report.render(Format::Text), "ok\n");
    assert_eq!(document(&report)["outputs"], serde_json::json!([]));
}

#[test]
fn test_an_output_the_bar_refuses_adds_nothing() {
    let config = format!("[surface.main]\nmonitors = [\"!DP-1\"]\n{ONLY_COMBINED}");
    let home = config_home("check-refused", &config);

    let report = report_with(&home, &[], connected(&["DP-1"]));

    assert!(report.is_valid(), "{}", report.render(Format::Text));
}

#[test]
fn test_a_config_that_cannot_be_loaded_still_lists_the_outputs_without_a_note() {
    let home = config_home("check-broken-outputs", "broken = = =");

    let read = report_with(&home, &[], connected(&["DP-1"]));
    let unread = report(&home, &[]);

    assert_eq!(document(&read)["outputs"], serde_json::json!(["DP-1"]));
    let text = unread.render(Format::Text);
    assert!(!text.contains("note:"), "{text}");
}

#[test]
fn test_a_module_placed_only_by_a_connected_content_is_not_also_checked_unplaced() {
    let config = format!("{ONLY_COMBINED}[modules.ghost]\nenable = true\n");
    let home = config_home("check-unplaced", &config);

    let report = report_with(&home, &[], connected(&["DP-1"]));

    assert_eq!(reported(&report), ["main[1,3]/ghost"]);
}

#[test]
fn test_a_module_the_bar_places_without_rules_keeps_its_bare_name() {
    let home = config_home(
        "check-bare",
        "[bar.other.options]\nleft = [\"ghost\"]\n\
         [[bar.other.rule]]\nmonitors = [\"DP-1\"]\noptions = { right = [\"ghost\"] }\n\
         [bar.main.options]\nleft = [\"ghost\"]\n",
    );
    write(&user_file(&home, "modules/ghost.lua"), "not lua (");

    let problems = problems(&home, &[]);

    assert_eq!(subjects(&problems), [("module", "ghost")]);
}

#[test]
fn test_a_style_sheet_names_the_variant_of_the_module_that_declares_it() {
    let home = config_home(
        "check-declared-variant",
        "[[bar.main.rule]]\nmonitors = [\"DP-1\"]\noptions = { left = [\"mine\"] }\n",
    );
    write(&user_file(&home, "modules/mine.lua"), SHEET_LESS_MODULE);

    let report = report_with(&home, &[], connected(&[]));

    let text = report.render(Format::Text);
    assert!(text.contains("declared by main[1]/mine\n"), "{text}");
}

#[test]
fn test_the_reader_gives_the_names_or_the_reason_it_failed() {
    let wait = Duration::from_secs(5);

    let read = outputs::read(|| Ok::<_, String>(vec!["DP-1".to_owned()]), wait);
    let failed = outputs::read(|| Err::<Vec<String>, _>("no Wayland display"), wait);

    assert_eq!(read, connected(&["DP-1"]));
    assert_eq!(failed, not_read());
}

#[test]
fn test_a_reader_that_never_answers_ends_as_timed_out() {
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let never = move || {
        let _ = blocked.recv();
        Ok::<Vec<String>, String>(Vec::new())
    };

    let outputs = outputs::read(never, Duration::from_millis(20));

    assert_eq!(outputs, Outputs::NotRead("timed out".to_owned()));
    drop(release);
}

/// Each `[bar.<name>]` gets one note, which leaves a valid setup valid; a surface gets none.
#[test]
fn test_each_deprecated_bar_table_is_noted_once_without_failing_the_check() {
    let home = config_home(
        "check-deprecated",
        "[bar.main]\n[bar.side]\n[surface.other]\n",
    );

    let report = report(&home, &[]);
    let text = report.render(Format::Text);

    assert!(report.is_valid(), "{text}");
    for name in ["main", "side"] {
        let note = format!(
            "note: [bar.{name}] is deprecated and stops loading in v0.26.0: \
             run `cranky config migrate`\n"
        );
        assert_eq!(text.matches(&note).count(), 1, "{text}");
    }
    assert!(!text.contains("[bar.other]"), "{text}");
}

/// A configuration whose only module is `probe`, subscribing to `subscriptions`.
fn notified_home(name: &str, table: &str, subscriptions: &str) -> TestHome {
    let home = config_home(
        name,
        &format!("{table}[surface.main]\nmodule = \"probe\"\n"),
    );
    let script = format!(
        "function init() end\nfunction refresh() end\n\
         function metadata() return {{ styles = {{ \"base\" }}, subscriptions = {{ {subscriptions} }} }} end\n\
         function render() return ui.text(\"x\") end\n"
    );
    write(&user_file(&home, "modules/probe.lua"), &script);
    home
}

const UNHEARD: &str = "note: notifications are enabled, but no module the check loaded \
     subscribes to \"notifications\", so nothing shows them (modules embedded at run time are \
     not seen)\n";

#[test]
fn test_enabled_notifications_nothing_subscribes_to_are_noted_and_are_no_problem() {
    let home = notified_home("check-unheard", "[notifications]\nenabled = true\n", "");
    let report = report(&home, &[]);
    assert_eq!(report.render(Format::Text), format!("ok\n{UNHEARD}"));
    assert_eq!(report.problem_count(), 0);
    assert_eq!(
        document(&report),
        serde_json::json!({ "ok": true, "outputs": null, "problems": [] })
    );
}

#[test]
fn test_a_subscriber_or_notifications_off_leave_no_note() {
    let enabled = "[notifications]\nenabled = true\n";
    let heard = notified_home("check-heard", enabled, "\"notifications\"");
    assert_eq!(report(&heard, &[]).render(Format::Text), "ok\n");
    let disabled = "[notifications]\nenabled = false\n";
    let silent = notified_home("check-off", disabled, "");
    assert_eq!(report(&silent, &[]).render(Format::Text), "ok\n");
}

#[test]
fn test_both_notes_are_printed_the_outputs_one_first() {
    let config = format!("[notifications]\nenabled = true\n{ONLY_COMBINED}");
    let home = config_home("check-two-notes", &config);
    let text = report(&home, &[]).render(Format::Text);
    let notes: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("note:"))
        .collect();
    assert_eq!(notes.len(), 2, "{text}");
    assert!(notes[0].starts_with("note: outputs not read"), "{text}");
    assert!(text.ends_with(UNHEARD), "{text}");
}

/// One note per module, however many surfaces hold it, which leaves a valid setup valid.
#[test]
fn test_a_module_using_old_names_is_noted_once_without_failing_the_check() {
    let tables = "[surface.main]\nmodule = \"probe\"\n[surface.side]\nmodule = \"probe\"\n";
    let home = config_home("check-old-names", tables);
    let script = "function metadata() return { styles = { \"base\" } } end\n\
         function render() return ui.text(bar.name) end\n";
    write(&user_file(&home, "modules/probe.lua"), script);

    let report = report(&home, &[]);
    let text = report.render(Format::Text);

    assert!(report.is_valid(), "{text}");
    let note = "note: module `probe` uses `bar`, deprecated and gone in v0.26.0: use `surface`\n";
    assert_eq!(text.matches(note).count(), 1, "{text}");
}
