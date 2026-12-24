//! Reloading a module: every site configured with its name gets a fresh actor, on the
//! surface it was spawned on.
use super::super::{ModuleRegistry, ModuleSiteInfo};
use super::{
    FAILING_INIT, LoadedBar, PLAIN_MODULE, TestDeps, TestRegistryPort, config_from, loaded,
    test_deps, write_user_module,
};
use cranky_config::domain::{Config, EngineId, EngineSelection, ModuleConfig};
use cranky_events::signals::SignalKind;
use cranky_module_runtime::ports::{LazySite, ModuleRegistryPort, ModuleSetup, RegistryLoadError};
use cranky_primitives::{LayoutSurface, ModuleId, ModuleName, ModuleOptions};
use cranky_render::styling::domain::StyleSheetName;

/// Bug A regression: `reload_module` used to rebuild a reloaded
/// module's `ModuleContext` via `.with_parent(parent_id)` alone, never
/// chaining `.with_surface(...)` — so hot-reloading a module embedded
/// via `ui.module()` inside an open popup/panel/tooltip silently reset
/// its `LayoutSurface` back to the `Bar` default, breaking where its
/// Wayland subsurface gets parented. `build_site_context` — now shared
/// by `spawn_all`, `spawn_module_lazy` and `reload_module` — must carry
/// the site's recorded surface forward across a reload instead.
#[test]
fn test_reload_preserves_embedded_surface() {
    cranky_test_utils::block_on(async {
        let mut bar = LoadedBar::new();
        // Spawn "calendar" lazily, embedded under the root as a Popup site — mirroring a
        // module embedded via `ui.module()` inside an open `ui.popup`.
        let site = bar
            .site_named("calendar")
            .with_surface(LayoutSurface::Popup);
        let id = bar.spawn(site).unwrap();
        let surface_of =
            |registry: &ModuleRegistry| registry.sites.get(&id).map(ModuleSiteInfo::surface);
        assert_eq!(surface_of(&bar.registry), Some(LayoutSurface::Popup));

        // Trigger a reload for that module name — the same path a module
        // script or config hot-reload drives.
        let setup = ModuleSetup::new(&bar.config, &bar.deps);
        let name = ModuleName::new("calendar");
        bar.registry.reload_module(&name, setup).unwrap();

        // The recorded site facts must survive the reload...
        assert_eq!(surface_of(&bar.registry), Some(LayoutSurface::Popup));
        // ...and the ModuleContext `reload_module` actually builds for the
        // rebuilt actor must carry that surface, not reset to
        // `ModuleContext::new`'s `LayoutSurface::Bar` default.
        let (ctx, _sender) = bar.registry.build_site_context(id, &bar.deps);
        assert_eq!(ctx.surface(), LayoutSurface::Popup);
    });
}

/// A registry over `home` that loaded the root and the module `name`, with its configuration
/// and the actor dependencies a reload needs.
fn loaded_with(
    home: &cranky_test_utils::TestHome,
    name: &str,
) -> (ModuleRegistry, Config, TestDeps) {
    let toml = format!("[bar.main.options]\nleft = [\"{name}\"]");
    let (registry, config) = loaded(home.env(), &toml);
    let deps = test_deps(&config);
    (registry, config, deps)
}

/// A reload hands back a sender for each site of the module, and records the sheets and
/// signals of the new script again.
#[test]
fn a_reload_rebuilds_each_site_of_the_module_and_records_its_styles_and_signals() {
    cranky_test_utils::block_on(async {
        let home = cranky_test_utils::TestHome::new("registry");
        let (mut registry, config, deps) = loaded_with(&home, "clock");
        let clock = ModuleName::new("clock");
        // A second site of the same module, embedded lazily under the first one.
        let configured = registry.name_to_ids[&clock][0];
        let nested = LazySite::new(configured, crate::app::test_fakes::main_key(clock.clone()));
        registry
            .spawn_module(nested, ModuleSetup::new(&config, &deps))
            .unwrap();
        registry.style_to_modules.clear();
        registry.active_signals.clear();
        let mut sites = registry.name_to_ids[&clock].clone();
        sites.sort_unstable_by_key(|id| id.value());
        assert_eq!(sites.len(), 2, "the module must sit at two sites");

        let senders = registry
            .reload_module(&clock, ModuleSetup::new(&config, &deps))
            .unwrap();

        let mut reloaded: Vec<ModuleId> = senders.keys().copied().collect();
        reloaded.sort_unstable_by_key(|id| id.value());
        assert_eq!(reloaded, sites);
        let sheet = StyleSheetName::new("clock").unwrap();
        assert_eq!(registry.modules_using_style(&sheet), [clock]);
        assert!(registry.active_signals.contains(&SignalKind::Time));
    });
}

#[test]
fn a_reload_reports_a_script_that_is_gone() {
    let home = cranky_test_utils::TestHome::new("registry");
    write_user_module(home.path(), "gone.lua", PLAIN_MODULE);
    let (mut registry, config, deps) = loaded_with(&home, "gone");
    std::fs::remove_file(home.config_dir().as_path().join("modules/gone.lua")).unwrap();

    let gone = ModuleName::new("gone");
    let result = registry.reload_module(&gone, ModuleSetup::new(&config, &deps));
    assert!(matches!(result, Err(RegistryLoadError::ModuleNotFound(name)) if name == gone));
}

#[test]
fn a_reload_reports_a_failing_init() {
    let home = cranky_test_utils::TestHome::new("registry");
    write_user_module(home.path(), "flaky.lua", PLAIN_MODULE);
    let (mut registry, config, deps) = loaded_with(&home, "flaky");
    write_user_module(home.path(), "flaky.lua", FAILING_INIT);

    let flaky = ModuleName::new("flaky");
    match registry.reload_module(&flaky, ModuleSetup::new(&config, &deps)) {
        Err(RegistryLoadError::ModuleInit {
            module_name,
            source,
        }) => {
            assert_eq!(module_name, flaky);
            assert!(source.to_string().contains("boom"), "{source}");
        }
        other => panic!(
            "expected an init error, got {:?}",
            other.map(|senders| senders.len())
        ),
    }
}

/// The site's recorded configuration pins the engine a reload uses.
#[test]
fn a_reload_reports_an_unsupported_engine() {
    let home = cranky_test_utils::TestHome::new("registry");
    let (mut registry, config, deps) = loaded_with(&home, "clock");
    let clock = ModuleName::new("clock");
    let id = registry.name_to_ids[&clock][0];
    let python = EngineSelection::Explicit(EngineId::new("python"));
    let pinned = ModuleConfig::new(clock.clone(), ModuleOptions::default()).with_engine(python);
    registry.module_configs.insert(id, pinned);

    let result = registry.reload_module(&clock, ModuleSetup::new(&config, &deps));
    let expected = RegistryLoadError::UnsupportedEngine {
        engine: "python".to_string(),
        module_name: clock,
    };
    assert_eq!(result.err(), Some(expected));
}

/// A Lua module script that subscribes to metrics and renders nothing.
const METRICS_MODULE: &str = r#"
    function metadata() return { subscriptions = { "metrics" }, styles = {} } end
    function render(monitor) return ui.text("") end
"#;

/// A reload whose new script no longer subscribes to a signal drops that signal from the
/// active ones, so the adapter supervisor can stop its adapter.
#[test]
fn a_reload_that_drops_a_subscription_drops_it_from_the_active_signals() {
    cranky_test_utils::block_on(async {
        let home = cranky_test_utils::TestHome::new("registry");
        write_user_module(home.path(), "meter.lua", METRICS_MODULE);
        let (mut registry, config, deps) = loaded_with(&home, "meter");
        assert!(registry.active_signals.contains(&SignalKind::Metrics));

        write_user_module(home.path(), "meter.lua", PLAIN_MODULE);
        let meter = ModuleName::new("meter");
        registry
            .reload_module(&meter, ModuleSetup::new(&config, &deps))
            .unwrap();

        assert!(!registry.active_signals.contains(&SignalKind::Metrics));
    });
}

/// One render pass of a fixed tree on `DP-1`, written into `stats`.
fn pass_into(stats: &std::sync::Arc<cranky_module_runtime::domain::ModuleStats>) {
    use cranky_module_runtime::test_support::{
        MockLayoutEngine, PipelineFixture, TestModulePort, process_monitor,
    };
    let node = cranky_render::vdom::domain::VNode::new_rect(
        cranky_render::vdom::domain::ElementSelectors::default(),
        cranky_render::vdom::domain::Interactions::default(),
    );
    let mut pipeline = cranky_module_runtime::domain::RenderPipeline::new()
        .with_stats(std::sync::Arc::clone(stats));
    let mut fixture = PipelineFixture::<MockLayoutEngine>::default();
    let monitor = cranky_primitives::MonitorId::new("DP-1");
    process_monitor(
        &mut pipeline,
        &TestModulePort::new(node),
        fixture.ctx(&monitor),
    );
}

fn renders(stats: &cranky_module_runtime::domain::ModuleStats) -> u64 {
    stats
        .snapshot()
        .get(&cranky_primitives::MonitorId::new("DP-1"))
        .map_or(0, cranky_module_runtime::domain::MonitorStats::renders)
}

/// A module respawned under its name keeps its totals: through a reload of the module, and through
/// a configuration that gives it another id.
#[test]
fn a_respawned_module_keeps_its_stats_also_under_another_module_id() {
    cranky_test_utils::block_on(async {
        let home = cranky_test_utils::TestHome::new("registry");
        let (mut registry, config, deps) = loaded_with(&home, "clock");
        let clock = ModuleName::new("clock");
        let id = registry.name_to_ids[&clock][0];
        let (ctx, _sender) = registry.build_site_context(id, &deps);
        let entry = std::sync::Arc::clone(ctx.stats());
        pass_into(&entry);

        registry
            .reload_module(&clock, ModuleSetup::new(&config, &deps))
            .unwrap();
        let (ctx, _sender) = registry.build_site_context(id, &deps);
        assert!(std::sync::Arc::ptr_eq(ctx.stats(), &entry));
        assert_eq!(renders(ctx.stats()), 1);

        // Another module declared before it gives `clock` another id.
        let other = config_from("[bar.main.options]\nleft = [\"calendar\", \"clock\"]");
        TestRegistryPort::load(&mut registry, &other).unwrap();
        let new_id = registry.name_to_ids[&clock][0];
        assert_ne!(new_id, id);
        let (ctx, _sender) = registry.build_site_context(new_id, &deps);
        assert!(std::sync::Arc::ptr_eq(ctx.stats(), &entry));
        assert_eq!(ctx.stats().since(), entry.since());
        pass_into(ctx.stats());
        assert_eq!(renders(&entry), 2);
        assert_eq!(deps.handles().stats().entries().len(), 1);
    });
}

/// Two sites of one name, whatever their id, write into one entry.
#[test]
fn the_sites_of_one_name_share_an_entry() {
    cranky_test_utils::block_on(async {
        let home = cranky_test_utils::TestHome::new("registry");
        let (mut registry, config, deps) = loaded_with(&home, "clock");
        let clock = ModuleName::new("clock");
        let configured = registry.name_to_ids[&clock][0];
        let nested = LazySite::new(configured, crate::app::test_fakes::main_key(clock.clone()));
        registry
            .spawn_module(nested, ModuleSetup::new(&config, &deps))
            .unwrap();
        let ids = registry.name_to_ids[&clock].clone();
        assert_eq!(ids.len(), 2);
        let (first, _) = registry.build_site_context(ids[0], &deps);
        let (second, _) = registry.build_site_context(ids[1], &deps);
        assert!(std::sync::Arc::ptr_eq(first.stats(), second.stats()));
        pass_into(first.stats());
        pass_into(second.stats());
        assert_eq!(renders(first.stats()), 2);
        assert_eq!(deps.handles().stats().entries().len(), 1);
    });
}
