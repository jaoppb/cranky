//! Tests for `ModuleRegistry`: loading a configuration, spawning and lazily spawning actors,
//! reloading a module, and the style resolver each actor gets.
mod bars;
mod deprecations;
mod fonts;
mod lifecycle;
mod loading;
mod reload;
mod styles;
mod variants;

use super::{ModuleRegistry, WatchLayoutSender};
use cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory;
use cranky_config::adapters::dto::ConfigDto;
use cranky_config::domain::Config;
use cranky_config::ports::FontValidatorPort;
use cranky_env::domain::AppEnvironment;
use cranky_events::signals::SignalHub;
use cranky_module_runtime::ports::{
    LazySite, ModuleHandles, ModuleRegistryPort, ModuleRuntimeDependencies, ModuleSenders,
    ModuleSetup, RegistryLoadError,
};
use cranky_module_runtime::test_support::{
    MockDisplaySender, MockLayoutSender, MockSurfaceManager, MockUiSender,
};
use cranky_primitives::{BarName, ModuleId, ModuleName};
use std::sync::Arc;

/// Accepts every font family, so a configuration parses without a font lookup.
struct MockValidator;

impl FontValidatorPort for MockValidator {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// The registry port as `CrankyApp` drives it, with the mock senders the tests use.
pub(super) type TestRegistryPort = dyn ModuleRegistryPort<
        TinySkiaCanvasFactory,
        MockLayoutSender,
        MockDisplaySender,
        MockUiSender,
        WatchLayoutSender,
    >;

/// The dependencies an actor spawned by a test is built with.
pub(super) type TestDeps = ModuleRuntimeDependencies<
    TinySkiaCanvasFactory,
    MockLayoutSender,
    MockDisplaySender,
    MockUiSender,
>;

/// The configuration `toml` describes.
pub(super) fn config_from(toml: &str) -> Config {
    let dto: ConfigDto = toml::from_str(toml).unwrap();
    dto.into_domain(&MockValidator).unwrap()
}

/// An environment whose home, cache and runtime directories are all `home`.
pub(super) fn env_at(home: &std::path::Path) -> Arc<AppEnvironment> {
    Arc::new(AppEnvironment::new(
        cranky_env::domain::BaseDirectories::new(cranky_env::domain::XdgDirs::new(
            cranky_env::domain::XdgStateHome::new(home.to_path_buf()),
            cranky_env::domain::CrankyConfigDir::new(home.join(".config/cranky")),
            cranky_env::domain::XdgRuntimeDir::new(home.to_path_buf()),
        )),
        cranky_env::domain::RustLog::new(String::new()),
        None,
    ))
}

/// A fresh registry over `env` that has loaded `toml`, with the configuration it loaded.
pub(super) fn loaded(env: Arc<AppEnvironment>, toml: &str) -> (ModuleRegistry, Config) {
    let mut registry = ModuleRegistry::new(env);
    let config = config_from(toml);
    TestRegistryPort::load(&mut registry, &config).unwrap();
    (registry, config)
}

/// Actor dependencies over a hub for `config`, a surface manager that does nothing and
/// senders that drop what they get.
pub(super) fn test_deps(config: &Config) -> TestDeps {
    ModuleRuntimeDependencies::new(
        ModuleHandles::new(
            Arc::new(SignalHub::new(config.clone())),
            Arc::new(MockSurfaceManager),
            ModuleSenders::new(
                Arc::new(MockLayoutSender),
                Arc::new(MockDisplaySender),
                Arc::new(MockUiSender),
            ),
        ),
        TinySkiaCanvasFactory::new(),
    )
}

/// A configuration with a `bar` root and nothing else.
pub(super) const BAR_ONLY: &str = "[bar.main]";

/// A registry over a `/tmp` home that loaded a bare `bar` root, with the configuration it
/// loaded, the root's id and the dependencies its actors are spawned with.
pub(super) struct LoadedBar {
    pub(super) registry: ModuleRegistry,
    pub(super) config: Config,
    pub(super) root: ModuleId,
    pub(super) deps: TestDeps,
}

impl LoadedBar {
    pub(super) fn new() -> Self {
        let (registry, config) = loaded(env_at(std::path::Path::new("/tmp")), BAR_ONLY);
        let root = *TestRegistryPort::root_modules(&registry)
            .get(&(BarName::main(), cranky_primitives::ContentVariant::none()))
            .unwrap();
        let deps = test_deps(&config);
        Self {
            registry,
            config,
            root,
            deps,
        }
    }

    /// The site of the module `name` embedded under the root, by name alone.
    pub(super) fn site_named(&self, name: &str) -> LazySite {
        LazySite::new(
            self.root,
            crate::app::test_fakes::main_key(ModuleName::new(name)),
        )
    }

    /// Spawns `site` lazily and returns the id it was given.
    pub(super) fn spawn(&mut self, site: LazySite) -> Result<ModuleId, RegistryLoadError> {
        self.registry
            .spawn_module(site, ModuleSetup::new(&self.config, &self.deps))
            .map(|spawned| spawned.id())
    }
}
/// Writes the user module script `file` (name and extension) under `home`.
pub(super) fn write_user_module(home: &std::path::Path, file: &str, source: &str) {
    let dir = home.join(".config/cranky/modules");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(file), source).unwrap();
}

/// A Lua module script whose `init` raises "boom".
pub(super) const FAILING_INIT: &str = r#"
    function init() error("boom") end
    function render(monitor) return ui.text("") end
"#;

/// A Lua module script that renders nothing and declares no metadata.
pub(super) const PLAIN_MODULE: &str = r#"
    function render(monitor) return ui.text("") end
"#;
