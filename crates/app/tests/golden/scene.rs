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
use cranky_render::vdom::domain::styling_bridge::TreeRole;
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
    tree_role: TreeRole,
}

impl Scene {
    /// The row of `case` in `orientation`, in the engine `engine`.
    pub(crate) fn set_up(case: &Case, orientation: Orientation, engine: &str) -> Outcome<Self> {
        let embed = Embed::named(case.module());
        let mut scene = Self::load(case, orientation, (&embed, engine))?;
        scene.call(case.calls())?;
        Ok(scene)
    }

    /// The module `embed` names, under the configuration and signals of `source`.
    pub(crate) fn embedded(
        source: &Case,
        orientation: Orientation,
        embed: &Embed,
    ) -> Outcome<Self> {
        Self::load(source, orientation, (embed, "lua"))
    }

    /// A module of a user's own, written as `script` in Lua with the sheet `sheet`, both
    /// named `name`, in a horizontal or vertical bar.
    pub(crate) fn written(
        orientation: Orientation,
        (name, script, sheet): (&str, &str, &str),
    ) -> Outcome<Self> {
        Self::written_in((name, "lua"), orientation, (script, sheet))
    }

    /// The same, with the script written in `engine`.
    pub(crate) fn written_in(
        (name, engine): (&str, &str),
        orientation: Orientation,
        (script, sheet): (&str, &str),
    ) -> Outcome<Self> {
        let home = TestHome::new("golden");
        let config = configuration(&home, "")?;
        for (path, text) in [
            (format!("modules/{name}.{engine}"), script),
            (format!("styles/{name}.css"), sheet),
        ] {
            let file = home.config_dir().as_path().join(path);
            let parent = file.parent().ok_or("a file with no folder")?;
            std::fs::create_dir_all(parent).map_err(because("the module's folder"))?;
            std::fs::write(file, text).map_err(because("the module's file"))?;
        }
        let bar = BarView::new(BarName::main(), orientation.edge(), BAR_SIZE);
        let embed = Embed::named(name);
        let module = initialised((&embed, engine), &home, (&config, &bar))?;
        Ok(Self {
            home,
            bar,
            module,
            tree_role: TreeRole::Placed,
        })
    }

    fn load(
        case: &Case,
        orientation: Orientation,
        (embed, engine): (&Embed, &str),
    ) -> Outcome<Self> {
        let home = TestHome::new("golden");
        let config = configuration(&home, case.overlay())?;
        let bar = BarView::new(BarName::main(), orientation.edge(), BAR_SIZE);
        let module = initialised((embed, engine), &home, (&config, &bar))?;
        let tree_role = if embed.name.as_str() == "bar" {
            TreeRole::BarRoot
        } else {
            TreeRole::Placed
        };
        let mut scene = Self {
            home,
            bar,
            module,
            tree_role,
        };
        scene.feed(case, config);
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

    pub(crate) const fn tree_role(&self) -> TreeRole {
        self.tree_role
    }

    pub(crate) const fn bar(&self) -> &BarView {
        &self.bar
    }

    /// Gives the home the user's own `base.css`, which replaces the built-in one.
    pub(crate) fn theme(&self, base: &str) -> Outcome {
        self.restyle("base.css", base)
    }

    /// Gives the home the user's own sheet `file`, which replaces the built-in one.
    pub(crate) fn restyle(&self, file: &str, sheet: &str) -> Outcome {
        let folder = self.home.config_dir().as_path().join("styles");
        std::fs::create_dir_all(&folder).map_err(because("the styles folder"))?;
        std::fs::write(folder.join(file), sheet).map_err(because("the user's sheet"))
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

/// A module to load and the options of the call that embeds it.
#[derive(Debug, Clone)]
pub(crate) struct Embed {
    name: ModuleName,
    call: ModuleOptions,
}

impl Embed {
    /// The module `name`, embedded with no options of its own.
    pub(crate) fn named(name: &str) -> Self {
        Self::with(ModuleName::new(name), ModuleOptions::default())
    }

    /// The module `name`, embedded with the options `call`.
    pub(crate) const fn with(name: ModuleName, call: ModuleOptions) -> Self {
        Self { name, call }
    }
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

/// The module `embed` names in `engine`, initialised as the bar `home_bar` initialises it.
fn initialised(
    (embed, engine): (&Embed, &str),
    home: &TestHome,
    (config, bar): (&Config, &BarView),
) -> Outcome<Box<dyn AnyModulePort>> {
    let name = embed.name.clone();
    let selection = EngineSelection::Explicit(EngineId::new(engine));
    let mut module = load_module(&name, &selection, home).map_err(because(engine))?;
    let options = embed.call.merged_over(&options_of(config, &name));
    let module_config = ModuleConfig::new(name, options).with_engine(selection);
    module
        .init(&module_config, &InitContext::new(config, bar))
        .map_err(because("init"))?;
    Ok(module)
}
