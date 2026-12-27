//! Tests of the `when` builtin library, imported by a probe module in each engine.

use super::tests::{collect_texts, render_on};
use super::*;
use cranky_config::domain::{Config, EngineId, EngineSelection, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions};
use cranky_test_utils::TestHome;

const ENGINES: [&str; 2] = ["lua", "rhai"];
/// 2026-10-15 08:25:07 UTC.
const NOW: i64 = 1_792_052_707;
const HOUR: i64 = 3_600;
const DAY: i64 = 86_400;

/// The probe of `engine` that writes the instant `unix` under the option whose Lua and Rhai
/// literals are `option`.
fn script(engine: &str, option: (&str, &str), unix: i64) -> String {
    if engine == "lua" {
        format!(
            "local when = require(\"when\")\n\
             function metadata() return {{ subscriptions = {{ \"time\" }} }} end\n\
             function render(monitor)\n\
             local rules, taken = when.rules({})\n\
             return ui.flex({{ children = {{ ui.text(when.label(rules, {unix}, signals.time.unix)),\n\
             ui.text(tostring(taken)) }} }}) end",
            option.0
        )
    } else {
        format!(
            "import \"when\" as when;\n\
             fn metadata() {{ #{{ subscriptions: [\"time\"] }} }}\n\
             fn render(monitor) {{\n\
             let parsed = when::rules({});\n\
             ui.flex(#{{ children: [ui.text(when::label(sys, parsed.rules, {unix}, signals.time.unix)),\n\
             ui.text(parsed.taken.to_string())] }}) }}",
            option.1
        )
    }
}

/// The user module `probe` whose script in `engine` is `source`, initialised.
fn probe(engine: &str, source: &str) -> Box<dyn AnyModulePort> {
    let home = TestHome::new("when-library");
    let modules = home.config_dir().modules_dir();
    std::fs::create_dir_all(&modules).unwrap();
    std::fs::write(modules.join(format!("probe.{engine}")), source).unwrap();
    let name = ModuleName::new("probe");
    let pin = EngineSelection::Explicit(EngineId::new(engine));
    let mut module = BuiltinModules::find_module(&name, &pin, &home.env()).unwrap();
    let config = ModuleConfig::new(name, ModuleOptions::default());
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    module
}

/// The texts `engine` draws for the instant `ago` seconds before [`NOW`] under `option`: the
/// label, and whether the option was taken.
fn label(engine: &str, option: (&str, &str), ago: i64) -> Vec<String> {
    let source = script(engine, option, NOW.saturating_sub(ago));
    let mut module = probe(engine, &source);
    let hub = SignalHub::new(Config::default());
    hub.time_tx().send_replace(cranky_time::LocalTime::utc(NOW));
    module.refresh(&hub, &[SignalKind::Time]);
    let mut texts = Vec::new();
    collect_texts(&render_on(module.as_ref(), "DP-1"), &mut texts);
    texts
}

fn both(value: &str) -> (&str, &str) {
    (value, value)
}

#[test]
fn test_the_default_says_the_hour_today_then_yesterday_then_the_date() {
    let none = ("nil", "()");
    for engine in ENGINES {
        for (ago, expected) in [
            (HOUR, "07:25"),
            (9 * HOUR, "yesterday 23:25"),
            (DAY, "yesterday 08:25"),
            (2 * DAY, "13/10"),
            (400 * DAY, "10/09"),
        ] {
            assert_eq!(
                label(engine, none, ago),
                [expected, "true"],
                "{engine}: {ago}"
            );
        }
    }
}

#[test]
fn test_a_string_is_one_rule_for_every_age() {
    for engine in ENGINES {
        let drawn = label(engine, both("\"%Y-%m-%d\""), 400 * DAY);
        assert_eq!(drawn, ["2025-09-10", "true"], "{engine}");
    }
}

#[test]
fn test_age_says_how_long_ago_in_the_largest_unit() {
    for engine in ENGINES {
        for (ago, expected) in [
            (0, "now"),
            (59, "now"),
            (60, "1m"),
            (HOUR - 1, "59m"),
            (HOUR, "1h"),
            (DAY - 1, "23h"),
            (3 * DAY, "3d"),
            (-60, "now"),
        ] {
            let drawn = label(engine, both("\"age\""), ago);
            assert_eq!(drawn, [expected, "true"], "{engine}: {ago}");
        }
    }
}

#[test]
fn test_the_first_matching_rule_wins_and_the_default_takes_the_rest() {
    let rules = (
        "{ { under = \"2h\", format = \"age\" }, { days = 0, format = \"today\" }, \
         { under = \"30d\", days = 6, format = \"week\" } }",
        "[#{ under: \"2h\", format: \"age\" }, #{ days: 0, format: \"today\" }, \
         #{ under: \"30d\", days: 6, format: \"week\" }]",
    );
    for engine in ENGINES {
        for (ago, expected) in [
            (HOUR, "1h"),
            (2 * HOUR, "today"),
            (DAY, "week"),
            (6 * DAY, "week"),
            (7 * DAY, "08/10"),
        ] {
            assert_eq!(
                label(engine, rules, ago),
                [expected, "true"],
                "{engine}: {ago}"
            );
        }
    }
}

#[test]
fn test_what_is_no_rule_is_left_out_and_said() {
    let cases = [
        both("7"),
        ("{}", "[]"),
        (
            "{ { day = 0, format = \"x\" } }",
            "[#{ day: 0, format: \"x\" }]",
        ),
        (
            "{ { under = \"2 hours\", format = \"x\" } }",
            "[#{ under: \"2 hours\", format: \"x\" }]",
        ),
        (
            "{ { days = -1, format = \"x\" } }",
            "[#{ days: -1, format: \"x\" }]",
        ),
        ("{ { days = 1 } }", "[#{ days: 1 }]"),
    ];
    for engine in ENGINES {
        for case in cases {
            let drawn = label(engine, case, HOUR);
            assert_eq!(drawn, ["07:25", "false"], "{engine}: {case:?}");
        }
    }
}
