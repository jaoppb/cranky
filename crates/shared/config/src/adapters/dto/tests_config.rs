//! Tests that a whole `config.toml` reaches the domain `Config`, table by table.
use super::*;

const FULL_CONFIG: &str = r#"
    [bar.main]
    module = "topbar"
    size = 42
    margin = { top = 1, bottom = 2, left = 3, right = 4 }

    [bar.main.options]
    left = ["clock"]

    [[bar.main.rule]]
    focused = false
    size = 24
    margin = { top = 5, bottom = 6, left = 7, right = 8 }

    [modules.clock]
    enable = false
    engine = "rhai"
    format = "%H"

    [rendering]
    mode = "immediate"
    fps_limit = 30

    [metrics]
    update_interval_ms = 2500

    [tooltip]
    padding = 9

    [popup]
    behavior = "per_monitor"

    [stats]
    record = true
    interval_secs = 30
"#;

struct AnyFamily;

impl crate::ports::FontValidatorPort for AnyFamily {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

fn parse_config(toml_str: &str) -> Result<crate::domain::Config, toml::de::Error> {
    let dto: ConfigDto = toml::from_str(toml_str)?;
    Ok(valid(dto))
}

/// The configuration `dto` describes, which must break no rule.
fn valid(dto: ConfigDto) -> crate::domain::Config {
    dto.into_domain(&AnyFamily)
        .unwrap_or_else(|errors| panic!("{errors:?}"))
}

/// The `[top, bottom, left, right]` offsets of `margin`.
fn sides(margin: &crate::domain::MarginConfig) -> [i32; 4] {
    [margin.top(), margin.bottom(), margin.left(), margin.right()]
        .map(crate::domain::MarginOffset::value)
}

/// The module `name` of `config`, if it has one.
fn module<'config>(
    config: &'config crate::domain::Config,
    name: &str,
) -> Option<&'config crate::domain::ModuleConfig> {
    config
        .modules()
        .get(&cranky_primitives::ModuleName::new(name))
}

#[test]
fn config_dto_carries_every_table_into_the_domain() {
    let config = parse_config(FULL_CONFIG).unwrap();

    let bar = config.bars().running();
    assert_eq!(bar.module().as_str(), "topbar");
    assert_eq!(bar.height().value(), 42);
    assert_eq!(sides(bar.margin()), [1, 2, 3, 4]);
    assert!(bar.options().get("left").is_some());
}

#[test]
fn config_dto_carries_the_unfocused_rule_into_the_domain() {
    let config = parse_config(FULL_CONFIG).unwrap();

    let resolved = config
        .bars()
        .running()
        .resolve("DP-1", cranky_primitives::MonitorFocus::Unfocused);
    assert_eq!(resolved.bar().height().value(), 24);
    assert_eq!(sides(resolved.bar().margin()), [5, 6, 7, 8]);
}

#[test]
fn config_dto_carries_the_module_tables_into_the_domain() {
    let config = parse_config(FULL_CONFIG).unwrap();

    let clock = module(&config, "clock").unwrap();
    assert!(!clock.is_enabled());
    assert_eq!(
        clock
            .engine()
            .as_explicit()
            .map(crate::domain::EngineId::as_str),
        Some("rhai")
    );
    assert!(clock.options().get("format").is_some());
}

#[test]
fn config_dto_carries_the_metrics_tooltip_and_popup_tables_into_the_domain() {
    let config = parse_config(FULL_CONFIG).unwrap();

    assert_eq!(config.metrics().update_interval_ms().value(), 2500);
    assert_eq!(
        config.tooltip().padding(),
        crate::domain::PaddingOffset::new(9)
    );
    assert_eq!(
        config.popup().behavior(),
        crate::domain::PopupBehavior::PerMonitor
    );
}

#[test]
fn config_dto_carries_the_stats_table_into_the_domain() {
    let config = parse_config(FULL_CONFIG).unwrap();
    assert_eq!(config.stats().record(), crate::domain::Recording::Enabled);
    assert_eq!(config.stats().interval_secs().secs(), 30);

    let absent = parse_config("").unwrap();
    assert_eq!(absent.stats().record(), crate::domain::Recording::Disabled);
    assert_eq!(absent.stats().interval_secs().secs(), 60);
}

#[test]
fn config_dto_refuses_a_stats_interval_out_of_bounds() {
    let error = parse_config("[stats]\ninterval_secs = 5")
        .unwrap_err()
        .to_string();
    assert!(error.contains("stats.interval_secs"), "{error}");
}

#[test]
fn config_dto_carries_the_notifications_table_into_the_domain() {
    let config = parse_config("[notifications]\nenabled = true\ntimeout_ms = 8000").unwrap();
    let notifications = config.notifications();
    assert_eq!(notifications.enabled(), crate::domain::Reception::Enabled);
    assert_eq!(notifications.timeout_ms().millis(), 8000);
}

#[test]
fn an_absent_or_off_notifications_table_gives_the_same_configuration() {
    let absent = parse_config("").unwrap();
    for off in ["[notifications]", "[notifications]\nenabled = false"] {
        assert_eq!(parse_config(off).unwrap(), absent, "{off}");
    }
}

#[test]
fn config_dto_carries_the_rendering_table_into_the_domain() {
    let timebased = FULL_CONFIG.replace(
        "mode = \"immediate\"\n    fps_limit = 30",
        "mode = \"timebased\"",
    );
    assert_ne!(timebased, FULL_CONFIG);
    assert_ne!(
        parse_config(&timebased).unwrap(),
        parse_config(FULL_CONFIG).unwrap()
    );
}

/// One module whose `enable` is not a bool, and one with options only.
const LOOSE_MODULES: &str = r#"
    [modules.options_only]
    enable = "yes"
    format = "a"

    [modules.detailed]
    format = "b"
"#;

#[test]
fn config_dto_enables_modules_on_the_auto_engine_unless_told_otherwise() {
    let config = parse_config(LOOSE_MODULES).unwrap();

    for name in ["options_only", "detailed"] {
        let module = module(&config, name).unwrap();
        assert!(module.is_enabled(), "{name} should be enabled");
        assert_eq!(
            module.engine(),
            &crate::domain::EngineSelection::Auto,
            "{name} should pick its engine automatically"
        );
        assert!(
            module.options().get("format").is_some(),
            "{name} keeps its options"
        );
    }
    let options_only = module(&config, "options_only").unwrap();
    assert!(
        options_only.options().get("enable").is_some(),
        "a non-bool enable lands among the options"
    );
}

#[test]
fn config_dto_reads_the_resolution_table_and_defaults_to_layer_first_with_lua() {
    use crate::domain::{PreferredEngine, ResolutionConfig, ResolutionOrder};

    let default = parse_config("").unwrap();
    assert_eq!(default.resolution(), &ResolutionConfig::default());

    let set =
        parse_config("[resolution]\norder = \"engine-first\"\nprefer_engine = \"rhai\"\n").unwrap();
    assert_eq!(
        set.resolution(),
        &ResolutionConfig::new(ResolutionOrder::EngineFirst, PreferredEngine::Rhai)
    );

    let order_only = parse_config("[resolution]\norder = \"engine-first\"\n").unwrap();
    assert_eq!(
        order_only.resolution().prefer_engine(),
        PreferredEngine::Lua
    );
}

#[test]
fn config_dto_rejects_an_unknown_resolution_value() {
    assert!(parse_config("[resolution]\norder = \"sideways\"\n").is_err());
    assert!(parse_config("[resolution]\nprefer_engine = \"python\"\n").is_err());
}

#[test]
fn config_dto_carries_the_mpris_table_into_the_domain() {
    let config = parse_config("[mpris]\non_pause = \"keep\"\npreferred = [\"spotify\"]").unwrap();
    assert_eq!(
        config.mpris().on_pause(),
        crate::domain::PauseBehaviour::Keep
    );
    assert_eq!(config.mpris().preferred(), ["spotify"]);
}

#[test]
fn a_wrong_mpris_value_fails_the_configuration() {
    assert!(parse_config("[mpris]\npriority = \"newest\"").is_err());
}

#[test]
fn test_the_images_table_is_read_and_refused_out_of_bounds() {
    let config = parse_config("[images]\nmax_side = 1024").unwrap();
    assert_eq!(config.images().max_side(), 1024);
    assert_eq!(config.images().cache_entries(), 32);
    assert!(parse_config("[images]\nmax_side = 4096").is_err());
}
