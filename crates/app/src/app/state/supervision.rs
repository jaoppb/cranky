//! What the app does about a module whose task panicked: it reports the module and marks it dead,
//! and a reload brings it back. Nothing restarts it.

use super::CrankyApp;
use cranky_module_runtime::domain::stats::StatsKey;
use cranky_module_runtime::ports::ModulePanic;
use cranky_primitives::{ModuleKey, ModuleName, ModuleSite};

/// Logs that the task of `module` panicked with `message`, and where its crash `report` is or why
/// there is none: the one place the panic of a module is reported, so what else wants to know
/// about it hooks in here. Out of line to keep its caller under `cognitive_complexity`.
fn log_module_panicked(module: &ModuleKey, message: &str, report: &str) {
    tracing::error!(
        %module,
        panic = %message,
        report = %report,
        "Module panicked and is dead until it is reloaded"
    );
}

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Reports the module whose task panicked, publishes the failure through the module-errors
    /// signal and marks its stats entry dead. A module the registry no longer knows, which a
    /// reload or a dropped variant took away, is ignored.
    pub(super) fn handle_module_panic(&mut self, panic: &ModulePanic) {
        let Some(key) = self.registry.module_keys().remove(&panic.id()) else {
            return;
        };
        let report = self.crashes.note_for(panic.id());
        log_module_panicked(&key, panic.message(), &report);
        self.dead.insert(StatsKey::from(&key));
        self.holds.lose(panic.id());
        let site = ModuleSite::new(self.registry.parent_of(panic.id()), key);
        self.record_module_error(site, format!("panicked: {}", panic.message()));
    }

    /// Forgets the panics of every copy of the module called `name`: its module-errors entries
    /// and its dead mark.
    pub(super) fn forget_panics_of(&mut self, name: &ModuleName) {
        self.dead.retain(|key| key.module() != name);
        let mut errors = self.hub().module_errors_rx().borrow().clone();
        errors.retain(|site, _| site.key().name() != name);
        let _ = self.hub().module_errors_tx().send(errors);
    }

    /// Forgets every panic and every module-errors entry.
    pub(super) fn forget_all_panics(&mut self) {
        self.dead.clear();
        let _ = self
            .hub()
            .module_errors_tx()
            .send(std::collections::HashMap::new());
    }
}
