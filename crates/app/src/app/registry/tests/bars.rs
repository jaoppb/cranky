//! One root and one set of module instances per bar: what each bar loads, the options layered on
//! each instance, the outputs it renders for, and what a reload or a lazy spawn reaches.
use super::super::ModuleRegistry;
use super::{TestRegistryPort, loaded, test_deps};
use cranky_config::domain::ModuleConfig;
use cranky_module_runtime::ports::{LazySite, ModuleRegistryPort, ModuleSetup};
use cranky_primitives::{BarName, DynamicValue, ModuleId, ModuleKey, ModuleName};

/// A third bar that places the clock with a format of its own.
const THIRD_BAR: &str = r#"
    [bar.third]
    module = "bar"

    [bar.third.options]
    left = ["clock"]

    [bar.third.modules.clock]
    format = "third"
"#;

const TWO_BARS: &str = r#"
    [modules.bar]
    title = "shared"
    keep = "base"

    [modules.clock]
    format = "base"
    zone = "utc"

    [bar.side]
    module = "bar"
    monitors = ["DP-*", "!DP-3"]

    [bar.side.options]
    left = ["calendar"]
    title = "side"

    [bar.side.modules.clock]
    format = "side"

    [bar.top]
    module = "bar"

    [bar.top.options]
    left = ["clock"]
    right = ["clock"]
"#;

fn bar(name: &str) -> BarName {
    BarName::new(name).unwrap()
}

fn root_of(registry: &ModuleRegistry, name: &str) -> ModuleId {
    *TestRegistryPort::root_modules(registry)
        .get(&bar(name))
        .unwrap()
}

fn options_of(registry: &ModuleRegistry, id: ModuleId) -> &cranky_primitives::ModuleOptions {
    registry
        .module_configs
        .get(&id)
        .map(ModuleConfig::options)
        .unwrap()
}

fn text(registry: &ModuleRegistry, id: ModuleId, key: &str) -> Option<String> {
    options_of(registry, id)
        .get(key)
        .and_then(DynamicValue::as_str)
        .map(str::to_owned)
}

fn instances_of(registry: &ModuleRegistry, name: &str, bar_name: &str) -> Vec<ModuleId> {
    let wanted = bar(bar_name);
    registry
        .name_to_ids
        .get(&ModuleName::new(name))
        .into_iter()
        .flatten()
        .copied()
        .filter(|id| registry.sites[id].key.bar() == &wanted)
        .collect()
}

/// The one instance of the module `name` in the bar `bar_name`.
fn sole_instance(registry: &ModuleRegistry, name: &str, bar_name: &str) -> ModuleId {
    let found = instances_of(registry, name, bar_name);
    let [only] = found.as_slice() else {
        panic!("expected one {name} in {bar_name}, got {found:?}");
    };
    *only
}

#[test]
fn every_bar_has_its_own_root_even_when_two_share_a_module() {
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, _config) = loaded(home.env(), TWO_BARS);

    let (top, side) = (root_of(&registry, "top"), root_of(&registry, "side"));

    assert_ne!(top, side);
    assert_eq!(TestRegistryPort::root_modules(&registry).len(), 2);
    for root in [top, side] {
        assert_eq!(TestRegistryPort::parent_of(&registry, root), None);
        assert_eq!(registry.sites[&root].key.name().as_str(), "bar");
    }
    assert_ne!(registry.sites[&top].key, registry.sites[&side].key);
}

#[test]
fn two_bars_sharing_a_module_keep_their_own_slot_lists() {
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, _config) = loaded(home.env(), TWO_BARS);

    let left_of = |name: &str| match options_of(&registry, root_of(&registry, name)).get("left") {
        Some(DynamicValue::Array(items)) => items.clone(),
        other => panic!("no left list: {other:?}"),
    };

    assert_eq!(left_of("top"), vec![DynamicValue::from("clock")]);
    assert_eq!(left_of("side"), vec![DynamicValue::from("calendar")]);
}

#[test]
fn a_root_layers_its_bar_options_over_its_modules_entry() {
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, _config) = loaded(home.env(), TWO_BARS);

    let side = root_of(&registry, "side");
    assert_eq!(text(&registry, side, "title").as_deref(), Some("side"));
    assert_eq!(text(&registry, side, "keep").as_deref(), Some("base"));
    let top = root_of(&registry, "top");
    assert_eq!(text(&registry, top, "title").as_deref(), Some("shared"));
}

#[test]
fn the_same_module_in_two_bars_is_two_instances_with_their_own_options() {
    let toml = format!("{TWO_BARS}{THIRD_BAR}");
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, _config) = loaded(home.env(), &toml);

    let top = sole_instance(&registry, "clock", "top");
    let third = sole_instance(&registry, "clock", "third");

    assert_ne!(top, third);
    assert_eq!(text(&registry, top, "format"), Some("base".into()));
    assert_eq!(text(&registry, third, "format"), Some("third".into()));
    assert_eq!(text(&registry, third, "zone"), Some("utc".into()));
    let third_root = root_of(&registry, "third");
    assert_eq!(
        TestRegistryPort::parent_of(&registry, third),
        Some(third_root)
    );
}

#[test]
fn a_module_a_bar_neither_places_nor_configures_is_not_loaded_in_it() {
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, _config) = loaded(home.env(), TWO_BARS);

    assert_eq!(instances_of(&registry, "calendar", "top"), []);
    assert_eq!(instances_of(&registry, "calendar", "side").len(), 1);
    // `[modules.clock]` alone loads nothing: `side` has it only through `[bar.side.modules.clock]`.
    assert_eq!(instances_of(&registry, "clock", "side").len(), 1);
}

#[test]
fn a_module_a_bar_configures_is_loaded_in_that_bar_only() {
    let toml = "[bar.main]\nmodule = \"bar\"\n[bar.main.modules.calendar]\nformat = \"x\"\n[bar.other]\nmodule = \"bar\"\n";
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, _config) = loaded(home.env(), toml);

    assert_eq!(instances_of(&registry, "calendar", "main").len(), 1);
    assert_eq!(instances_of(&registry, "calendar", "other"), []);
}

#[test]
fn a_site_keeps_the_outputs_its_bar_accepts() {
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, _config) = loaded(home.env(), TWO_BARS);

    let side = registry.sites[&root_of(&registry, "side")]
        .monitors
        .as_ref();
    assert!(side.is_some_and(|patterns| patterns.accepts("DP-1") && !patterns.accepts("DP-3")));
    let calendar = instances_of(&registry, "calendar", "side")[0];
    assert_eq!(registry.sites[&calendar].monitors.as_ref(), side);
    assert!(
        registry.sites[&root_of(&registry, "top")]
            .monitors
            .is_none()
    );
}

#[test]
fn an_actor_context_carries_its_bar_and_outputs() {
    let home = cranky_test_utils::TestHome::new("registry-bars");
    let (registry, config) = loaded(home.env(), TWO_BARS);
    let deps = test_deps(&config);

    let (ctx, _sender) = registry.build_site_context(root_of(&registry, "side"), &deps);

    assert_eq!(ctx.bar(), &bar("side"));
    assert!(
        ctx.monitors()
            .is_some_and(|patterns| patterns.accepts("DP-2"))
    );
}

#[test]
fn a_reload_reaches_the_instance_of_every_bar() {
    cranky_test_utils::block_on(async {
        let toml = format!("{TWO_BARS}{THIRD_BAR}");
        let home = cranky_test_utils::TestHome::new("registry-bars");
        let (mut registry, config) = loaded(home.env(), &toml);
        let deps = test_deps(&config);

        let senders = registry
            .reload_module(&ModuleName::new("clock"), ModuleSetup::new(&config, &deps))
            .unwrap();

        let reloaded: std::collections::HashSet<ModuleId> = senders.keys().copied().collect();
        let expected: std::collections::HashSet<ModuleId> = [
            instances_of(&registry, "clock", "top"),
            instances_of(&registry, "clock", "side"),
            instances_of(&registry, "clock", "third"),
        ]
        .concat()
        .into_iter()
        .collect();
        assert_eq!(reloaded, expected);
        assert_eq!(reloaded.len(), 3);
    });
}

#[test]
fn a_lazy_spawn_takes_the_bar_the_key_names_and_layers_that_bars_options() {
    cranky_test_utils::block_on(async {
        let home = cranky_test_utils::TestHome::new("registry-bars");
        let (mut registry, config) = loaded(home.env(), TWO_BARS);
        let deps = test_deps(&config);
        let side_root = root_of(&registry, "side");
        let key = ModuleKey::from_name(bar("side"), ModuleName::new("clock"));
        let call = cranky_primitives::ModuleOptions::new(
            [("zone".to_string(), DynamicValue::from("local"))].into(),
        );

        let spawned = registry
            .spawn_module(
                LazySite::new(side_root, key.clone()).with_options(call),
                ModuleSetup::new(&config, &deps),
            )
            .unwrap();

        let id = spawned.id();
        assert_eq!(registry.sites[&id].key, key);
        assert_eq!(
            registry.sites[&id].monitors,
            registry.sites[&side_root].monitors
        );
        assert_eq!(text(&registry, id, "format").as_deref(), Some("side"));
        assert_eq!(text(&registry, id, "zone").as_deref(), Some("local"));
    });
}
