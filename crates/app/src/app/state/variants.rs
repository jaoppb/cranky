//! The content variants of the bars with content rules: created when the first output that runs
//! one appears, dropped when its last output goes.

use std::collections::BTreeMap;

use cranky_module_runtime::ports::ModuleSetup;
use cranky_primitives::{BarName, ContentVariant, ModuleId, MonitorId};

use cranky_config::domain::{BarConfig, accepts_output};

use super::CrankyApp;

/// A bar and one of its content variants.
type VariantKey = (BarName, ContentVariant);

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Brings the loaded variants of every bar with content rules in line with the outputs that
    /// are live now: spawns each variant an output runs and none loaded, drops each loaded one no
    /// output runs. Says whether any variant came or went, in which case the adapters its modules
    /// subscribe to and a render are due.
    pub(super) fn reconcile_variants(&mut self) -> bool {
        let wanted = self.wanted_variants();
        let stale: Vec<VariantKey> = self
            .loaded_variants()
            .into_iter()
            .filter(|key| !wanted.contains_key(key))
            .collect();
        let missing: Vec<(VariantKey, MonitorId)> = wanted
            .into_iter()
            .filter(|(key, _)| !self.registry.root_modules().contains_key(key))
            .filter(|(key, _)| !self.failed_variants.contains(key))
            .collect();
        if stale.is_empty() && missing.is_empty() {
            return false;
        }
        for key in &stale {
            self.drop_variant(key);
        }
        for (key, output) in &missing {
            self.spawn_variant(key, output);
        }
        self.read_model
            .set_root_modules(self.registry.root_modules().clone());
        self.refresh_module_lists();
        true
    }

    /// The variants the live outputs run, each with the first output that runs it, for the bars
    /// that have content rules.
    fn wanted_variants(&self) -> BTreeMap<VariantKey, MonitorId> {
        let live: Vec<MonitorId> = self
            .hub()
            .monitor_scales_rx()
            .borrow()
            .keys()
            .cloned()
            .collect();
        let bars = self.read_model.config().bars();
        let runs = bars
            .iter()
            .filter(|bar| bar.has_content_rules())
            .flat_map(|bar| outputs_by_variant(bar, &live));
        let mut wanted = BTreeMap::new();
        for (key, output) in runs {
            wanted.entry(key).or_insert(output);
        }
        wanted
    }

    /// The loaded variants of the bars that have content rules.
    fn loaded_variants(&self) -> Vec<VariantKey> {
        let bars = self.read_model.config().bars();
        self.registry
            .root_modules()
            .keys()
            .filter(|(name, _)| bars.get(name).is_some_and(BarConfig::has_content_rules))
            .cloned()
            .collect()
    }

    /// Stops the variant `key` and forgets what the app kept of its modules: layout senders and
    /// the sizes they reported.
    fn drop_variant(&mut self, key: &VariantKey) {
        let ids = self.registry.drop_variant(key);
        for id in &ids {
            self.layout_senders.remove(id);
        }
        self.forget_sizes_of(&ids, key);
        log_variant_dropped(key, ids.len());
    }

    /// Forgets the sizes the modules `ids` of the variant `key` reported, in the read model and
    /// on the hub.
    fn forget_sizes_of(&mut self, ids: &[ModuleId], key: &VariantKey) {
        for sizes in self.read_model.module_sizes_mut().values_mut() {
            sizes.retain(|id, _| !ids.contains(id));
        }
        for layouts in self.read_model.computed_layouts_mut().values_mut() {
            layouts.retain(|id, _| !ids.contains(id));
        }
        let mut reported = self.hub().module_sizes_rx().borrow().clone();
        let forgotten = reported
            .values_mut()
            .map(|sizes| sizes.forget_variant(&key.0, &key.1))
            .filter(|forgot| *forgot)
            .count();
        if forgotten > 0 {
            let _ = self.hub().module_sizes_tx().send(reported);
        }
    }

    /// Loads and spawns the variant `key`, which `output` runs; when it fails nothing of it
    /// stays, and the failure is remembered until the next reload of the configuration.
    fn spawn_variant(&mut self, key: &VariantKey, output: &MonitorId) {
        let setup = ModuleSetup::new(self.read_model.config(), &self.deps);
        match self.registry.spawn_variant(key, setup) {
            Ok(senders) => {
                log_variant_spawned(key, output, senders.len());
                self.layout_senders.extend(senders);
            }
            Err(error) => {
                log_variant_failed(key, output, &error);
                self.failed_variants.insert(key.clone());
            }
        }
    }
}

/// The variant `bar` runs on each of the outputs `live` that its own `monitors` accept.
fn outputs_by_variant(bar: &BarConfig, live: &[MonitorId]) -> Vec<(VariantKey, MonitorId)> {
    let accepted = live
        .iter()
        .filter(|output| accepts_output(bar.monitors(), output.as_str()));
    accepted
        .map(|output| {
            let key = (bar.name().clone(), bar.content_variant(output.as_str()));
            (key, output.clone())
        })
        .collect()
}

/// Logs that the variant `key` of a bar started its modules for `output`, `count` of them.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_variant_spawned(key: &VariantKey, output: &MonitorId, count: usize) {
    tracing::info!(bar = %key.0, variant = %key.1, output = %output, count, "Started the content variant of a bar");
}

/// Logs that the variant `key` of a bar stopped its `count` modules, no output running it any
/// more.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_variant_dropped(key: &VariantKey, count: usize) {
    tracing::info!(bar = %key.0, variant = %key.1, count, "Stopped the content variant of a bar");
}

/// Logs that the variant `key` of a bar could not load for `output`, so that output shows no
/// content for the bar until the configuration reloads.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_variant_failed(
    key: &VariantKey,
    output: &MonitorId,
    error: &cranky_module_runtime::ports::RegistryLoadError,
) {
    tracing::error!(bar = %key.0, variant = %key.1, output = %output, %error, "Could not load the content variant of a bar");
}
