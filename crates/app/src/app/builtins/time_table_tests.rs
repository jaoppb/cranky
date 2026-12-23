//! Tests of `signals.time`: Lua and Rhai scripts receive the same table, with the zone name
//! present when it is known and an absent value when it is not.

use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;
use cranky_scripting::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use cranky_scripting::ports::ScriptEnginePort;

/// Renders every field of `signals.time` joined by `|`, with `none` for an absent zone name.
const LUA_PROBE: &str = r#"
    function init() end
    function metadata() return { subscriptions = { "time" }, styles = {} } end
    function refresh() end
    function render(monitor)
        local t = signals.time
        local fields = { t.rfc3339, t.zone_name == nil and "none" or t.zone_name, t.abbreviation,
            t.offset_seconds, t.year, t.month, t.day, t.hour, t.minute, t.second }
        for index, value in ipairs(fields) do fields[index] = tostring(value) end
        return ui.text({ text = table.concat(fields, "|") })
    end
"#;

/// The Rhai twin of [`LUA_PROBE`]; a zone name whose key is missing renders as `missing`.
const RHAI_PROBE: &str = r#"
    fn metadata() { #{ subscriptions: ["time"], styles: [] } }
    fn refresh() {}
    fn render(monitor) {
        let t = signals.time;
        let zone = if !("zone_name" in t) { "missing" } else if t.zone_name == () { "none" } else { t.zone_name };
        ui.text(`${t.rfc3339}|${zone}|${t.abbreviation}|${t.offset_seconds}|${t.year}|${t.month}|${t.day}|${t.hour}|${t.minute}|${t.second}`)
    }
"#;

/// The text the probe of `engine` renders after a refresh with the time `time`.
fn probe_text(engine: &dyn ScriptEnginePort, source: &str, time: cranky_time::LocalTime) -> String {
    let mut module = engine.load_module("time_probe", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("time_probe"), ModuleOptions::default());
    module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    let hub = SignalHub::new(Config::default());
    hub.time_tx().send(time).unwrap();
    module.refresh(&hub, &[SignalKind::Time]);
    let node = module.render_on(&MonitorId::new("DP-1"));
    let VNodeKind::Text { text } = node.kind() else {
        panic!("Expected a text node, got {:?}", node.tag());
    };
    text.as_str().to_string()
}

/// The texts the Lua and the Rhai probe render for `time`.
fn both_probes(time: &cranky_time::LocalTime) -> [String; 2] {
    [
        probe_text(&LuaEngineAdapter::default(), LUA_PROBE, time.clone()),
        probe_text(&RhaiEngineAdapter::default(), RHAI_PROBE, time.clone()),
    ]
}

/// 2026-11-18T11:06:40Z in `America/Sao_Paulo`, read from the zone fixtures of `cranky-time`.
fn sao_paulo_time() -> cranky_time::LocalTime {
    let database =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../shared/time/fixtures/zoneinfo");
    let environment =
        cranky_time::Environment::new(Some("America/Sao_Paulo"), "/nonexistent", vec![database]);
    let instant = std::time::UNIX_EPOCH
        .checked_add(std::time::Duration::from_secs(1_795_000_000))
        .unwrap();
    cranky_time::Clock::new().at_instant(instant, &environment)
}

#[test]
fn test_time_table_with_a_named_zone_is_the_same_in_lua_and_rhai() {
    let expected = "2026-11-18T08:06:40-03:00|America/Sao_Paulo|-03|-10800|2026|11|18|8|6|40";
    assert_eq!(both_probes(&sao_paulo_time()), [expected, expected]);
}

#[test]
fn test_time_table_without_a_zone_name_holds_an_absent_value_in_lua_and_rhai() {
    let expected = "2026-11-18T11:06:40+00:00|none|UTC|0|2026|11|18|11|6|40";
    assert_eq!(
        both_probes(&cranky_time::LocalTime::utc(1_795_000_000)),
        [expected, expected]
    );
}
