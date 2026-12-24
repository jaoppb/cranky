//! A case's module, loaded and fed: the configuration, the script and the calls made on it.

use crate::case::{BAR_SIZE, Case, Orientation};
use crate::signals::publish_time;
use crate::support::{Outcome, because};
use cranky::app::load_module;
use cranky_config::adapters::ConfigAdapter;
use cranky_config::domain::{BarConfig, Config, EngineId, EngineSelection, ModuleConfig};
use cranky_config::ports::FontValidatorPort;
use cranky_env::domain::AppEnvironment;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{
    AnyModulePort, BarView, InitContext, RenderContext, ScriptArgs, ScriptCtx,
};
use cranky_primitives::geometry::Scale;
use cranky_primitives::{BarName, FunctionName, ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNode;
use cranky_test_utils::TestHome;
use std::collections::HashMap;
use std::sync::Arc;

/// The output every case renders on.
const OUTPUT: &str = "DP-1";

/// A font validator that accepts every family: the goldens draw with the pinned font alone.
struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// The module of one row, initialised, refreshed and called.
pub(crate) struct Scene {
    home: TestHome,
    bar: BarView,
    module: Box<dyn AnyModulePort>,
}

impl Scene {
    /// The row of `case` in `orientation`, in the engine `engine`.
    pub(crate) fn set_up(case: &Case, orientation: Orientation, engine: &str) -> Outcome<Self> {
        let home = TestHome::new("golden");
        let config = configuration(&home, case.overlay())?;
        let bar = BarView::new(BarName::main(), orientation.edge(), BAR_SIZE);
        let module = initialised((case.module(), engine), &home, (&config, &bar))?;
        let mut scene = Self { home, bar, module };
        scene.feed(case, config);
        scene.call(case.calls())?;
        Ok(scene)
    }

    /// Refreshes the module from a hub holding the case's signals.
    fn feed(&mut self, case: &Case, config: Config) {
        let hub = SignalHub::new(config);
        let scales = HashMap::from([(MonitorId::new(OUTPUT), Scale::new(1.0))]);
        hub.monitor_scales_tx().send_replace(scales);
        publish_time(&hub);
        let mut changed = case.publish(&hub);
        changed.push(SignalKind::Time);
        self.module.refresh(&hub, &changed);
    }

    fn call(&mut self, functions: &[&str]) -> Outcome {
        let monitor = MonitorId::new(OUTPUT);
        for function in functions {
            let args = ScriptArgs::new(ScriptCtx::click(Some(&monitor)), &[]);
            self.module
                .call_function_with_args(&FunctionName::new(*function), &args)
                .map_err(because(function))?;
        }
        Ok(())
    }

    /// The tree the script renders.
    pub(crate) fn tree(&self) -> Outcome<VNode> {
        let monitor = MonitorId::new(OUTPUT);
        self.module
            .try_render(&RenderContext::new(&monitor, &self.bar))
            .map_err(because("render"))
    }

    pub(crate) fn module(&self) -> &dyn AnyModulePort {
        self.module.as_ref()
    }

    pub(crate) const fn bar(&self) -> &BarView {
        &self.bar
    }

    /// The environment of the empty home the module was loaded from.
    pub(crate) fn environment(&self) -> Arc<AppEnvironment> {
        self.home.env()
    }
}

/// Merges `overlay` into `base`: tables key by key, anything else replaces.
fn merge(base: &mut toml::Table, overlay: toml::Table) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(base)), toml::Value::Table(value)) => merge(base, value),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// The embedded `config.toml` with `overlay` merged over it, loaded as the bar loads a file.
fn configuration(home: &TestHome, overlay: &str) -> Outcome<Config> {
    let mut table: toml::Table = toml::from_str(cranky_embedded::config::source())
        .map_err(because("the embedded config.toml"))?;
    merge(
        &mut table,
        toml::from_str(overlay).map_err(because("the case's overlay"))?,
    );
    let file = home.config_file().path().to_path_buf();
    std::fs::create_dir_all(home.config_dir().as_path()).map_err(because("the config folder"))?;
    std::fs::write(file, table.to_string()).map_err(because("the config file"))?;
    ConfigAdapter::new(AnyFont, home)
        .load_initial()
        .map_err(because("the configuration"))
}

/// The options the configuration gives the module `name`, the bar's root taking the bar's.
fn options_of(config: &Config, name: &ModuleName) -> ModuleOptions {
    let options = if name.as_str() == "bar" {
        config.bars().get(&BarName::main()).map(BarConfig::options)
    } else {
        config.modules().get(name).map(ModuleConfig::options)
    };
    options.cloned().unwrap_or_default()
}

/// The module `name` in `engine`, initialised as the bar `home_bar` initialises it.
fn initialised(
    (name, engine): (&str, &str),
    home: &TestHome,
    (config, bar): (&Config, &BarView),
) -> Outcome<Box<dyn AnyModulePort>> {
    let name = ModuleName::new(name);
    let selection = EngineSelection::Explicit(EngineId::new(engine));
    let mut module = load_module(&name, &selection, home).map_err(because(engine))?;
    let options = options_of(config, &name);
    let module_config = ModuleConfig::new(name, options).with_engine(selection);
    module
        .init(&module_config, &InitContext::new(config, bar))
        .map_err(because("init"))?;
    Ok(module)
}
