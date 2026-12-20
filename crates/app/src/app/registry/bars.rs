//! What each bar loads: its root, the modules it places and the options layered on each of them.
use cranky_config::domain::{BarConfig, Config, ModuleConfig};
use cranky_primitives::{ContentVariant, DynamicValue, ModuleName, ModuleOptions};
use std::collections::HashSet;

/// A bar of a configuration, which decides what the bar loads and how each module is configured.
#[derive(Debug, Clone)]
pub(super) struct BarScope<'a> {
    config: &'a Config,
    bar: &'a BarConfig,
    variant: ContentVariant,
}

impl<'a> BarScope<'a> {
    /// The scope of `bar` within `config`, in the variant no content rule matches.
    pub(super) const fn new(config: &'a Config, bar: &'a BarConfig) -> Self {
        Self {
            config,
            bar,
            variant: ContentVariant::none(),
        }
    }

    /// This scope in `variant`, whose content `bar` already carries.
    pub(super) fn in_variant(mut self, variant: ContentVariant) -> Self {
        self.variant = variant;
        self
    }

    /// The content variant of the bar this scope loads.
    pub(super) const fn variant(&self) -> &ContentVariant {
        &self.variant
    }

    /// The bar itself.
    pub(super) const fn bar(&self) -> &'a BarConfig {
        self.bar
    }

    /// The configuration the bar is part of.
    pub(super) const fn config(&self) -> &'a Config {
        self.config
    }

    /// The module `name` as the bar loads it: the engine `[modules.<name>]` pins, if any, and the
    /// options `[modules.<name>]`, under `[bar.<bar>.modules.<name>]`, under `call`; tables merge
    /// and anything else replaces.
    pub(super) fn module(&self, name: &ModuleName, call: &ModuleOptions) -> ModuleConfig {
        let pinned = self.config.modules().get(name);
        let shared = pinned
            .map(ModuleConfig::options)
            .cloned()
            .unwrap_or_default();
        let in_bar = self
            .bar
            .module_options(name.as_str())
            .map_or_else(|| shared.clone(), |options| options.merged_over(&shared));
        let module = ModuleConfig::new(name.clone(), call.merged_over(&in_bar));
        with_pinned_engine(module, pinned)
    }

    /// The root of the bar, whose options are `[modules.<root>]` under `[bar.<bar>.options]`, and
    /// the modules it places: those it configures under `[bar.<bar>.modules]`, which
    /// `[modules.<name>]` has not switched off, then those its `left`, `center` and `right` name,
    /// each once.
    pub(super) fn modules(&self) -> (ModuleConfig, Vec<ModuleConfig>) {
        let root_name = self.bar.module();
        let pinned = self.config.modules().get(root_name);
        let base = pinned
            .map(ModuleConfig::options)
            .cloned()
            .unwrap_or_default();
        let root = ModuleConfig::new(root_name.clone(), self.bar.options().merged_over(&base));
        let root = with_pinned_engine(root, pinned);
        let configured = self.bar.module_names().map(ModuleName::new).filter(|name| {
            self.config
                .modules()
                .get(name)
                .is_none_or(ModuleConfig::is_enabled)
        });
        let placed = slot_module_names(root.options());
        let mut seen = HashSet::from([root_name.clone()]);
        let children = configured
            .chain(placed)
            .filter(|name| seen.insert(name.clone()))
            .map(|name| self.module(&name, &ModuleOptions::default()))
            .collect();
        (root, children)
    }
}

/// `module` running on the engine `pinned`, the module's `[modules.<name>]` entry, pins, if it
/// pins one.
fn with_pinned_engine(module: ModuleConfig, pinned: Option<&ModuleConfig>) -> ModuleConfig {
    let engine = pinned.map_or_default(|entry| entry.engine().clone());
    module.with_engine(engine)
}

/// The root of `bar` and the modules it places, as `BarScope::modules` lists them.
pub(in crate::app) fn bar_modules(
    config: &Config,
    bar: &BarConfig,
) -> (ModuleConfig, Vec<ModuleConfig>) {
    BarScope::new(config, bar).modules()
}

/// The module names, in order, listed in the `left`, `center` and `right` options, skipping a
/// section that is not a list and an item that is not a string.
fn slot_module_names(options: &ModuleOptions) -> Vec<ModuleName> {
    ["left", "center", "right"]
        .into_iter()
        .filter_map(|section| match options.get(section) {
            Some(DynamicValue::Array(items)) => Some(items),
            _ => None,
        })
        .flatten()
        .filter_map(|item| item.as_str().map(ModuleName::new))
        .collect()
}
