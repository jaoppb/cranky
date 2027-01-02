//! Loading a configuration: the root, its configured children and the modules its sections
//! name, each at its own site.
use super::super::bars::BarScope;
use super::super::{ModuleRegistry, ModuleSiteInfo};
use super::{FAILING_INIT, TestRegistryPort, config_from, env_at, loaded, write_user_module};
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::SignalKind;
use cranky_images::domain::limits::{ImageLimits, SharedLimits};
use cranky_module_runtime::ports::RegistryLoadError;
use cranky_primitives::{BarName, LayoutSurface, ModuleId, ModuleName, ModuleOptions};
use cranky_render::styling::domain::StyleSheetName;

#[test]
fn test_module_registry_load() {
    let home = cranky_test_utils::TestHome::new("registry");
    let (registry, _config) = loaded(
        home.env(),
        r#"
            [bar.main.options]
            left = ["clock"]
        "#,
    );
    assert_eq!(TestRegistryPort::module_ids(&registry).len(), 2);
    assert!(!TestRegistryPort::root_modules(&registry).is_empty());
}

/// The root sits on the bar with no parent, and every child it loads, whether configured
/// under `[modules]` or only named in a root section, sits on the bar under the root.
#[test]
fn test_module_registry_load_places_children_under_the_root() {
    let home = cranky_test_utils::TestHome::new("registry");
    let (registry, _config) = loaded(
        home.env(),
        r#"
            [bar.main]
            module = "bar"

            [bar.main.options]
            left = ["clock"]

            [bar.main.modules.calendar]
        "#,
    );

    let root = *TestRegistryPort::root_modules(&registry)
        .get(&(BarName::main(), cranky_primitives::ContentVariant::none()))
        .unwrap();
    assert_eq!(TestRegistryPort::parent_of(&registry, root), None);
    for name in ["clock", "calendar"] {
        assert_child_of_root(&registry, root, &ModuleName::new(name));
    }
}

/// Checks the one module `name` sits on the bar under `root` and resolves from there.
fn assert_child_of_root(registry: &ModuleRegistry, root: ModuleId, name: &ModuleName) {
    let [child] = registry.name_to_ids[name].as_slice() else {
        panic!("expected one {name} module");
    };
    assert_eq!(TestRegistryPort::parent_of(registry, *child), Some(root));
    let key = crate::app::test_fakes::main_key(name.clone());
    assert_eq!(
        TestRegistryPort::resolve_site(registry, Some(root), &key),
        Some(*child)
    );
    assert_eq!(
        registry.sites.get(child).map(ModuleSiteInfo::surface),
        Some(LayoutSurface::Bar)
    );
}

/// The id `registry` loads `module` under, as a module of the default bar of `config`.
fn load_in_main_bar(
    registry: &mut ModuleRegistry,
    module: &ModuleConfig,
    config: &Config,
) -> Result<ModuleId, RegistryLoadError> {
    registry
        .load_single_module(module, (config, &BarName::main()))
        .map(|loaded| loaded.id)
}

#[test]
fn test_per_site_module_identity() {
    let mut registry = ModuleRegistry::new(env_at(std::path::Path::new("/tmp")));
    let config = config_from("[bar.main]");
    let calendar = ModuleConfig::new(ModuleName::new("calendar"), ModuleOptions::default());
    let (parent_a, parent_b) = (ModuleId::new(100), ModuleId::new(200));
    let scope = BarScope::new(&config, config.bars().running());
    let mut load_under = |parent: ModuleId| {
        let id = load_in_main_bar(&mut registry, &calendar, &config).unwrap();
        let site = ModuleSiteInfo::configured(&scope, calendar.name().clone(), Some(parent));
        registry.record_site(id, site);
        id
    };
    let (id_a, id_b) = (load_under(parent_a), load_under(parent_b));

    // Two sites embedding the same module name mint distinct ModuleIds.
    assert_ne!(id_a, id_b);

    // Each site resolves to its own actor, keyed by its own parent —
    // never to the other parent's child of the same name.
    let key = crate::app::test_fakes::main_key(ModuleName::new("calendar"));
    let resolve =
        |parent: u32| TestRegistryPort::resolve_site(&registry, Some(ModuleId::new(parent)), &key);
    assert_eq!(
        (resolve(100), resolve(200), resolve(999)),
        (Some(id_a), Some(id_b), None)
    );

    let parent_of = |id| registry.sites.get(&id).and_then(ModuleSiteInfo::parent);
    assert_eq!(
        (parent_of(id_a), parent_of(id_b)),
        (Some(parent_a), Some(parent_b))
    );
}

#[test]
fn test_module_registry_load_errors() {
    let home = cranky_test_utils::TestHome::new("registry");
    let mut registry = ModuleRegistry::new(home.env());
    let config = config_from(
        r#"
            [bar.main.options]
            left = ["nonexistent"]
        "#,
    );

    let result = TestRegistryPort::load(&mut registry, &config);
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        RegistryLoadError::ModuleNotFound(_)
    ));
}

/// A disabled `[modules.*]` entry is not loaded.
#[test]
fn a_disabled_module_is_not_loaded() {
    let home = cranky_test_utils::TestHome::new("registry");
    let toml = "[bar.main]\n[modules.calendar]\nenable = false";
    let (registry, _config) = loaded(home.env(), toml);
    assert!(
        !registry
            .name_to_ids
            .contains_key(&ModuleName::new("calendar"))
    );
    assert_eq!(TestRegistryPort::module_ids(&registry).len(), 1);
}

/// A `[modules.<root>]` entry configures the root, which is loaded once, with its options.
#[test]
fn the_root_configured_under_modules_is_loaded_once_with_those_options() {
    let home = cranky_test_utils::TestHome::new("registry");
    let toml = "[bar.main]\n[modules.bar]\nlabel = \"from-modules\"";
    let (registry, config) = loaded(home.env(), toml);
    let bar = ModuleName::new("bar");
    let [root] = registry.name_to_ids[&bar].as_slice() else {
        panic!(
            "expected one bar module, got {:?}",
            registry.name_to_ids[&bar]
        );
    };
    assert_eq!(
        TestRegistryPort::root_modules(&registry)
            .get(&(BarName::main(), cranky_primitives::ContentVariant::none())),
        Some(root)
    );
    let root_options = registry.module_configs.get(root).map(ModuleConfig::options);
    assert_eq!(
        root_options,
        config.modules().get(&bar).map(ModuleConfig::options)
    );
}

/// A root without a `[modules.<root>]` entry is configured from the options of its bar.
#[test]
fn the_root_without_a_modules_entry_takes_the_root_options() {
    let home = cranky_test_utils::TestHome::new("registry");
    let (registry, config) = loaded(home.env(), "[bar.main.options]\nlabel = \"x\"");
    let root = *TestRegistryPort::root_modules(&registry)
        .get(&(BarName::main(), cranky_primitives::ContentVariant::none()))
        .unwrap();
    let root_options = registry
        .module_configs
        .get(&root)
        .map(ModuleConfig::options);
    assert_eq!(root_options, Some(config.bars().running().options()));
}

/// A name the sections repeat, or that `[modules]` already configures, is loaded once,
/// and a section item that is not a name is ignored.
#[test]
fn a_section_module_already_loaded_is_not_loaded_again() {
    let home = cranky_test_utils::TestHome::new("registry");
    let toml = r#"
        [bar.main.options]
        left = ["clock", 7, "calendar"]
        right = ["clock", "calendar"]
        [modules.clock]
    "#;
    let (registry, _config) = loaded(home.env(), toml);
    for name in ["clock", "calendar"] {
        assert_eq!(
            registry.name_to_ids[&ModuleName::new(name)].len(),
            1,
            "{name}"
        );
    }
    assert_eq!(TestRegistryPort::module_ids(&registry).len(), 3);
}

#[test]
fn an_unsupported_engine_is_reported_with_the_engine_and_module() {
    let home = cranky_test_utils::TestHome::new("registry");
    let mut registry = ModuleRegistry::new(home.env());
    let toml = "[bar.main.options]\nleft = [\"clock\"]\n[modules.clock]\nengine = \"python\"";
    let result = TestRegistryPort::load(&mut registry, &config_from(toml));
    assert_eq!(
        result,
        Err(RegistryLoadError::UnsupportedEngine {
            engine: "python".to_string(),
            module_name: ModuleName::new("clock"),
        })
    );
}

#[test]
fn a_failing_init_is_reported_with_the_module_name_and_its_error() {
    let home = cranky_test_utils::TestHome::new("registry");
    write_user_module(home.path(), "failing.lua", FAILING_INIT);
    let mut registry = ModuleRegistry::new(home.env());
    let toml = "[bar.main.options]\nleft = [\"failing\"]";
    match TestRegistryPort::load(&mut registry, &config_from(toml)) {
        Err(RegistryLoadError::ModuleInit {
            module_name,
            source,
        }) => {
            assert_eq!(module_name, ModuleName::new("failing"));
            assert!(source.to_string().contains("boom"), "{source}");
        }
        other => panic!("expected an init error, got {other:?}"),
    }
}

#[test]
fn a_failing_init_is_counted_once_as_an_init_error_of_the_module_in_its_bar() {
    use cranky_module_runtime::domain::ScriptErrorKind;
    let home = cranky_test_utils::TestHome::new("registry");
    write_user_module(home.path(), "failing.lua", FAILING_INIT);
    let stats = std::sync::Arc::<cranky_module_runtime::domain::StatsTable>::default();
    let mut registry = ModuleRegistry::new(home.env()).with_stats(stats.clone());
    let toml = "[bar.main.options]\nleft = [\"failing\"]";
    assert!(TestRegistryPort::load(&mut registry, &config_from(toml)).is_err());

    // A module has its entry from the moment its `init` starts, which is what lets a hang in it
    // be reported, so `bar`, which loaded before the failing module, has one with no errors.
    let mut entries = stats.entries();
    entries.sort_by_key(|(key, _)| key.to_string());
    let names: Vec<String> = entries.iter().map(|(key, _)| key.to_string()).collect();
    assert_eq!(names, ["main/bar", "main/failing"]);
    assert_eq!(entries[0].1.script_errors().len(), 0);
    assert_eq!(entries[1].1.script_errors(), [(ScriptErrorKind::Init, 1)]);
}

/// A Lua module script subscribing to D-Bus and declaring the `watcher` sheet.
const WATCHER: &str = r#"
    function metadata()
        return { subscriptions = { { type = "dbus" } }, styles = { "watcher" } }
    end
    function render(monitor) return ui.text("") end
"#;

/// Loading a module records its D-Bus subscriptions, its signals, the sheets it uses and
/// its configuration under its name.
#[test]
fn a_loaded_module_records_its_subscriptions_styles_and_configuration() {
    let home = cranky_test_utils::TestHome::new("registry");
    write_user_module(home.path(), "watcher.lua", WATCHER);
    let (registry, _config) = loaded(home.env(), "[bar.main.options]\nleft = [\"watcher\"]");
    let watcher = ModuleName::new("watcher");
    let [id] = registry.name_to_ids[&watcher].as_slice() else {
        panic!("expected one watcher module");
    };
    assert_eq!(registry.dbus_subscriptions.len(), 1);
    let signals = TestRegistryPort::active_signal_subscriptions(&registry);
    assert!(signals.contains(&SignalKind::DBus), "{signals:?}");
    let sheet = StyleSheetName::new("watcher").unwrap();
    assert_eq!(
        registry.modules_using_style(&sheet),
        std::slice::from_ref(&watcher)
    );
    let configured = registry.module_configs.get(id).map(ModuleConfig::name);
    assert_eq!(configured, Some(&watcher));
}

/// An id is minted before the module is looked up, so a failed load still uses one up.
#[test]
fn a_failed_load_still_uses_up_an_id() {
    let mut registry = ModuleRegistry::new(env_at(std::path::Path::new("/tmp")));
    let config = config_from("[bar.main]");
    let module = |name: &str| ModuleConfig::new(ModuleName::new(name), ModuleOptions::default());
    assert!(load_in_main_bar(&mut registry, &module("does-not-exist"), &config).is_err());
    let id = load_in_main_bar(&mut registry, &module("calendar"), &config).unwrap();
    assert_eq!(id, ModuleId::new(1));
}

#[test]
fn loading_a_module_logs_the_sheets_it_depends_on() {
    let home = cranky_test_utils::TestHome::new("registry");
    let mut registry = ModuleRegistry::new(home.env());
    let config = config_from("[bar.main.options]\nleft = [\"clock\"]");
    let logs = cranky_test_utils::capture_logs(|| {
        TestRegistryPort::load(&mut registry, &config).unwrap();
    });
    let clock = registry.name_to_ids[&ModuleName::new("clock")][0];
    let expected = format!(
        "DEBUG cranky::app::registry: Registered module style dependencies module=clock \
         id={clock} styles=[\"clock\"]"
    );
    assert!(logs.contains(&expected), "{logs}");
}

#[test]
fn test_the_options_of_an_embed_beat_the_bars_own_options_for_that_module() {
    let config = config_from(
        "[bar.drawer]\n[bar.drawer.modules.calendar]\nsize = \"compact\"\nweek_numbers = true\n",
    );
    let call = ModuleOptions::new(std::collections::HashMap::from([(
        "size".to_string(),
        cranky_primitives::DynamicValue::String("full".to_string()),
    )]));
    let scope = BarScope::new(&config, config.bars().running());

    let module = scope.module(&ModuleName::new("calendar"), &call);

    let size = module
        .options()
        .get("size")
        .and_then(|value| value.as_str());
    assert_eq!(size, Some("full"));
    assert!(module.options().get("week_numbers").is_some());
}

/// A Lua module that imports the `options` library.
const IMPORTER: &str = r#"
    local options = require("options")
    function render(monitor) return ui.text("") end
"#;

/// Loading records the libraries a module imports, so that only its importers reload; `clear`
/// forgets them.
#[test]
fn a_loaded_module_records_the_libraries_it_imports() {
    let home = cranky_test_utils::TestHome::new("registry");
    write_user_module(home.path(), "importer.lua", IMPORTER);
    write_user_module(
        home.path(),
        "plain.lua",
        r#"function render(monitor) return ui.text("") end"#,
    );
    let (mut registry, _config) = loaded(
        home.env(),
        "[bar.main.options]\nleft = [\"importer\", \"plain\"]",
    );

    assert_eq!(
        registry.modules_using_library("options"),
        [ModuleName::new("importer")]
    );
    registry.clear();
    assert_eq!(
        registry.modules_using_library("options"),
        Vec::<ModuleName>::new()
    );
}

/// Modules that import the `options` library only when `later` is called, one for each engine.
const LATE_IMPORTERS: [(&str, &str); 2] = [
    (
        "late_lua.lua",
        r#"
            function later() require("options") end
            function render(monitor) return ui.text("") end
        "#,
    ),
    (
        "late_rhai.rhai",
        r#"
            fn later(ctx) { import "options" as options; }
            fn render(monitor) { ui.text("") }
        "#,
    ),
];

/// A library that a module first imports after `init` reloads it too, without loading it again.
#[test]
fn a_library_imported_after_init_counts_the_module_among_its_users() {
    let home = cranky_test_utils::TestHome::new("registry-late-import");
    for (file, source) in LATE_IMPORTERS {
        write_user_module(home.path(), file, source);
    }
    let (mut registry, _config) = loaded(
        home.env(),
        "[bar.main.options]\nleft = [\"late_lua\", \"late_rhai\"]",
    );
    assert_eq!(
        registry.modules_using_library("options"),
        Vec::<ModuleName>::new()
    );

    for name in ["late_lua", "late_rhai"] {
        call_later(&mut registry, &ModuleName::new(name));
    }

    let mut users = registry.modules_using_library("options");
    users.sort_by_key(ToString::to_string);
    assert_eq!(
        users,
        [ModuleName::new("late_lua"), ModuleName::new("late_rhai")]
    );
}

/// Writes the `options` library, which declares the sheet `brought`, into `home`.
fn write_styled_library(home: &cranky_test_utils::TestHome) {
    let lib = home.config_dir().as_path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let source = r#"return { metadata = function() return { styles = { "brought" } } end }"#;
    std::fs::write(lib.join("options.lua"), source).unwrap();
}

/// A sheet a library declares counts the module that imports the library among the sheet's users,
/// also when the import comes after `init`.
#[test]
fn the_sheet_of_a_library_counts_the_modules_that_import_it_among_its_users() {
    let home = cranky_test_utils::TestHome::new("registry-library-sheet");
    write_styled_library(&home);
    for (file, source) in [("importer.lua", IMPORTER), LATE_IMPORTERS[0]] {
        write_user_module(home.path(), file, source);
    }
    let (mut registry, _config) = loaded(
        home.env(),
        "[bar.main.options]\nleft = [\"importer\", \"late_lua\"]",
    );
    let sheet = StyleSheetName::new("brought").unwrap();
    assert_eq!(
        registry.modules_using_style(&sheet),
        [ModuleName::new("importer")]
    );

    call_later(&mut registry, &ModuleName::new("late_lua"));

    let mut users = registry.modules_using_style(&sheet);
    users.sort_by_key(ToString::to_string);
    assert_eq!(
        users,
        [ModuleName::new("importer"), ModuleName::new("late_lua")]
    );
}

/// Calls the script function `later` of the one module `name`.
fn call_later(registry: &mut ModuleRegistry, name: &ModuleName) {
    let id = registry.name_to_ids[name][0];
    let module = registry.modules.get_mut(&id).unwrap();
    module
        .call_function(&cranky_primitives::FunctionName::new("later"))
        .unwrap();
}

/// A load puts the `[images]` table of its configuration in force, the next one's replacing it,
/// and the defaults of the table are those of the image store.
#[test]
fn test_module_registry_load_puts_the_image_limits_in_force() {
    let home = cranky_test_utils::TestHome::new("registry-images");
    let limits = SharedLimits::default();
    let mut registry = ModuleRegistry::new(home.env()).with_image_limits(limits.clone());
    let set = "[images]\nmax_side = 256\nmax_source_mib = 2\ncache_entries = 8";

    TestRegistryPort::load(&mut registry, &config_from(set)).unwrap();
    assert_eq!(limits.get(), ImageLimits::new(256, 2 * 1024 * 1024, 8));

    TestRegistryPort::load(&mut registry, &config_from("")).unwrap();
    assert_eq!(limits.get(), ImageLimits::default());
}

#[test]
fn a_loaded_module_saves_in_the_store_the_registry_was_given() {
    use cranky_store::domain::{OwnerName, Value};
    use cranky_store::ports::Store;
    let home = cranky_test_utils::TestHome::new("registry");
    let script = r#"function init() sys.store.set("saved", true) end"#;
    write_user_module(home.path(), "saver.lua", script);
    let store = std::sync::Arc::new(cranky_store::adapters::MemoryStore::default());
    let mut registry = ModuleRegistry::new(home.env()).with_store(store.clone());
    let toml = "[bar.main.options]\nleft = [\"saver\"]";

    TestRegistryPort::load(&mut registry, &config_from(toml)).unwrap();

    let owner = store.open(&OwnerName::parse("saver").unwrap());
    assert_eq!(owner.get("saved"), Some(Value::Bool(true)));
}
