//! The content variants of a bar: each loaded as its own root and set of module instances,
//! all-or-nothing, and forgotten whole, for both script engines.
use super::super::ModuleRegistry;
use super::{TestRegistryPort, config_from, env_at, test_deps};
use cranky_config::domain::{Config, ModuleConfig};
use cranky_module_runtime::ports::{LazySite, ModuleRegistryPort, ModuleSetup};
use cranky_primitives::{BarName, ContentVariant, DynamicValue, ModuleId, ModuleKey, ModuleName};

/// A bar placing the clock, whose first rule swaps the slot list and the clock's format on
/// `DP-1` and whose second rule sets the clock's zone on `DP-*`, the module scripts all `engine`.
fn config_for(engine: &str) -> String {
    format!(
        r#"
        [modules.bar]
        engine = "{engine}"
        [modules.clock]
        engine = "{engine}"
        [modules.calendar]
        engine = "{engine}"

        [bar.main.options]
        left = ["clock"]
        [bar.main.modules.clock]
        format = "base"

        [[bar.main.rule]]
        monitors = ["DP-1"]
        options = {{ left = ["calendar"] }}
        modules = {{ clock = {{ format = "dp1" }} }}

        [[bar.main.rule]]
        monitors = ["DP-*"]
        modules = {{ clock = {{ zone = "dp" }} }}
        "#
    )
}

const ENGINES: [&str; 2] = ["lua", "rhai"];

fn key_of(variant: &[usize]) -> (BarName, ContentVariant) {
    (BarName::main(), ContentVariant::new(variant.to_vec()))
}

fn text(registry: &ModuleRegistry, id: ModuleId, key: &str) -> Option<String> {
    let options = registry.module_configs.get(&id).map(ModuleConfig::options);
    options
        .and_then(|options| options.get(key))
        .and_then(DynamicValue::as_str)
        .map(str::to_owned)
}

fn spawn(
    registry: &mut ModuleRegistry,
    config: &Config,
    variant: &(BarName, ContentVariant),
) -> Result<Vec<ModuleId>, cranky_module_runtime::ports::RegistryLoadError> {
    let deps = test_deps(config);
    let setup = ModuleSetup::new(config, &deps);
    let senders = TestRegistryPort::spawn_variant(registry, variant, setup)?;
    let mut ids: Vec<ModuleId> = senders.keys().copied().collect();
    ids.sort_by_key(|id| id.value());
    Ok(ids)
}

fn registry_of(toml: &str) -> (ModuleRegistry, Config) {
    let mut registry = ModuleRegistry::new(env_at(std::path::Path::new("/tmp")));
    let config = config_from(toml);
    TestRegistryPort::load(&mut registry, &config).unwrap();
    (registry, config)
}

#[test]
fn a_bar_with_content_rules_loads_nothing_until_a_variant_is_asked_for() {
    for engine in ENGINES {
        let (registry, _config) = registry_of(&config_for(engine));

        assert!(
            TestRegistryPort::root_modules(&registry).is_empty(),
            "{engine}"
        );
        assert!(
            TestRegistryPort::module_ids(&registry).is_empty(),
            "{engine}"
        );
    }
}

/// A registry with the plain variant and the one of both rules spawned, and their ids.
fn both_spawned(engine: &str) -> (ModuleRegistry, Config, Vec<ModuleId>, Vec<ModuleId>) {
    let (mut registry, config) = registry_of(&config_for(engine));
    let plain = spawn(&mut registry, &config, &key_of(&[])).unwrap();
    let both = spawn(&mut registry, &config, &key_of(&[0, 1])).unwrap();
    (registry, config, plain, both)
}

/// The slot list `left` the root `root` is configured with.
fn left_of(registry: &ModuleRegistry, root: ModuleId) -> Option<DynamicValue> {
    let options = registry.module_configs[&root].options();
    options.get("left").cloned()
}

/// The `clock` among `ids`.
fn clock_of(registry: &ModuleRegistry, ids: &[ModuleId]) -> ModuleId {
    let named = |id: &&ModuleId| registry.sites[*id].key.name().as_str() == "clock";
    *ids.iter().find(named).unwrap()
}

fn names(items: &[&str]) -> DynamicValue {
    let items = items.iter().map(|item| DynamicValue::from(*item));
    DynamicValue::from(items.collect::<Vec<_>>())
}

#[test]
fn two_variants_get_two_roots_with_their_own_slots() {
    cranky_test_utils::block_on(async {
        for engine in ENGINES {
            let (registry, _config, plain, both) = both_spawned(engine);

            let roots = TestRegistryPort::root_modules(&registry);
            assert_ne!(roots[&key_of(&[])], roots[&key_of(&[0, 1])], "{engine}");
            assert_eq!(plain.first(), Some(&roots[&key_of(&[])]), "{engine}");
            assert_eq!(
                left_of(&registry, plain[0]),
                Some(names(&["clock"])),
                "{engine}"
            );
            assert_eq!(
                left_of(&registry, both[0]),
                Some(names(&["calendar"])),
                "{engine}"
            );
        }
    });
}

#[test]
fn two_variants_place_a_module_with_their_own_options() {
    cranky_test_utils::block_on(async {
        for engine in ENGINES {
            let (registry, _config, plain, both) = both_spawned(engine);

            let (plain_clock, both_clock) =
                (clock_of(&registry, &plain), clock_of(&registry, &both));
            assert_eq!(
                text(&registry, plain_clock, "format").as_deref(),
                Some("base")
            );
            assert_eq!(
                text(&registry, both_clock, "format").as_deref(),
                Some("dp1")
            );
            assert_eq!(text(&registry, both_clock, "zone").as_deref(), Some("dp"));
            let key = &registry.sites[&both_clock].key;
            assert_eq!(key.variant(), &ContentVariant::new(vec![0, 1]));
            assert_eq!(key.to_string(), "main[1,2]/clock");
        }
    });
}

#[test]
fn a_variant_that_fails_to_load_leaves_nothing_behind() {
    cranky_test_utils::block_on(async {
        let toml = format!(
            "{}\n[[bar.main.rule]]\nmonitors = [\"DP-9\"]\noptions = {{ left = [\"clock\", \"missing\"] }}\n",
            config_for("lua")
        );
        let (mut registry, config) = registry_of(&toml);

        let error = spawn(&mut registry, &config, &key_of(&[2])).unwrap_err();

        assert!(error.to_string().contains("missing"), "{error}");
        assert!(TestRegistryPort::root_modules(&registry).is_empty());
        assert_eq!(TestRegistryPort::module_ids(&registry), []);
        assert!(TestRegistryPort::name_to_ids(&registry).is_empty());
        assert!(registry.sites.is_empty() && registry.site_index.is_empty());
        assert!(registry.module_configs.is_empty() && registry.signal_subscriptions.is_empty());
        assert!(TestRegistryPort::active_signal_subscriptions(&registry).is_empty());
        assert!(registry.actor_handles.is_empty() && registry.modules.is_empty());
        assert!(spawn(&mut registry, &config, &key_of(&[])).is_ok());
    });
}

/// Spawns `calendar` lazily under the root of the variant of both rules, and returns its id.
fn spawn_lazy_calendar(registry: &mut ModuleRegistry, config: &Config, root: ModuleId) -> ModuleId {
    let deps = test_deps(config);
    let key = ModuleKey::from_name(BarName::main(), ModuleName::new("calendar"))
        .in_variant(ContentVariant::new(vec![0, 1]));
    let site = LazySite::new(root, key);
    let spawned = registry.spawn_module(site, ModuleSetup::new(config, &deps));
    spawned.unwrap().id()
}

fn sorted(mut ids: Vec<ModuleId>) -> Vec<ModuleId> {
    ids.sort_by_key(|id| id.value());
    ids
}

#[test]
fn dropping_a_variant_forgets_its_modules_and_the_ones_embedded_below_them() {
    cranky_test_utils::block_on(async {
        for engine in ENGINES {
            let (mut registry, config, _plain, both) = both_spawned(engine);
            let lazy = spawn_lazy_calendar(&mut registry, &config, both[0]);

            let dropped = TestRegistryPort::drop_variant(&mut registry, &key_of(&[0, 1]));

            assert_eq!(
                sorted(dropped),
                sorted([both, vec![lazy]].concat()),
                "{engine}"
            );
        }
    });
}

#[test]
fn dropping_a_variant_leaves_the_other_variants_alone() {
    cranky_test_utils::block_on(async {
        for engine in ENGINES {
            let (mut registry, _config, plain, _both) = both_spawned(engine);

            TestRegistryPort::drop_variant(&mut registry, &key_of(&[0, 1]));

            assert_eq!(TestRegistryPort::module_ids(&registry), plain.as_slice());
            assert_eq!(TestRegistryPort::root_modules(&registry).len(), 1);
            let kept = |id: &ModuleId| plain.contains(id);
            assert!(registry.actor_handles.keys().all(kept), "{engine}");
            assert!(registry.sites.keys().all(kept), "{engine}");
            assert!(registry.site_index.values().all(kept), "{engine}");
        }
    });
}

#[test]
fn a_lazy_spawn_under_a_variant_takes_that_variants_options() {
    cranky_test_utils::block_on(async {
        let (mut registry, config) = registry_of(&config_for("lua"));
        let both = spawn(&mut registry, &config, &key_of(&[0, 1])).unwrap();
        let deps = test_deps(&config);
        let key = ModuleKey::from_name(BarName::main(), ModuleName::new("clock"))
            .in_variant(ContentVariant::new(vec![0, 1]));

        let spawned = registry
            .spawn_module(
                LazySite::new(both[0], key.clone()),
                ModuleSetup::new(&config, &deps),
            )
            .unwrap();

        let id = spawned.id();
        assert_eq!(registry.sites[&id].key, key);
        assert_eq!(text(&registry, id, "format").as_deref(), Some("dp1"));
        assert_eq!(
            registry.sites[&id].monitors,
            registry.sites[&both[0]].monitors
        );
        assert!(registry.sites[&id].monitors.accepts("DP-1"));
        assert!(!registry.sites[&id].monitors.accepts("DP-2"));
    });
}

#[test]
fn a_bar_without_content_rules_loads_the_same_ids_as_before() {
    for engine in ENGINES {
        let toml = format!(
            "[modules.bar]\nengine = \"{engine}\"\n[modules.clock]\nengine = \"{engine}\"\n[bar.main.options]\nleft = [\"clock\"]\n"
        );
        let (registry, _config) = registry_of(&toml);

        let ids: Vec<u32> = TestRegistryPort::module_ids(&registry)
            .iter()
            .map(|id| id.value())
            .collect();
        assert_eq!(ids, [0, 1], "{engine}");
        let roots = TestRegistryPort::root_modules(&registry);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[&key_of(&[])], ModuleId::new(0));
        assert!(
            registry
                .sites
                .values()
                .all(|site| site.key.variant().is_default())
        );
    }
}
