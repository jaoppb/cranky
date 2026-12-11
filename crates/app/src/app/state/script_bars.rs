//! What the application does with the bar commands modules send: the same planning as
//! `cranky bar`, with a failure shown as an error of the module that asked.

use super::CrankyApp;
use cranky_control::domain::{BarSelector, BarVerb, ErrorReply};
use cranky_events::signals::BarStatesMap;
use cranky_primitives::{ModuleId, ModuleSite};
use cranky_render::vdom::domain::BarVerb as ScriptVerb;
use cranky_render::vdom::domain::{BarCommand, BarMonitors, UiCommand};
use cranky_wayland::ports::DisplayServerPort;

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Carries out the commands that change which bars are shown, in order: a dismissal key
    /// hiding a bar, or a module asking to show, hide or toggle one. Any other command is left
    /// alone.
    pub(super) fn run_bar_commands(
        &self,
        commands: Vec<UiCommand>,
        display: &mut impl DisplayServerPort,
    ) {
        for command in commands {
            self.run_bar_command(command, display);
        }
    }

    /// Carries out one command that changes which bars are shown.
    fn run_bar_command(&self, command: UiCommand, display: &mut impl DisplayServerPort) {
        match command {
            UiCommand::HideBar(site) => self.hide_bar_at(&site, display),
            UiCommand::Bar { command, origin } => {
                self.run_module_bar_command((&command, origin), display);
            }
            _ => {}
        }
    }

    /// Plans `command` and applies it, or records why it names nothing as an error of `origin`.
    fn run_module_bar_command(
        &self,
        (command, origin): (&BarCommand, ModuleId),
        display: &mut impl DisplayServerPort,
    ) {
        match self.plan_module_bar_command(command) {
            Ok(Some(states)) => self.apply_bar_states(states, display),
            Ok(None) => {}
            Err(error) => self.record_origin_error(origin, error.message().to_string()),
        }
    }

    /// What `command` does to the bars; nothing when it targets the focused output and none is.
    fn plan_module_bar_command(
        &self,
        command: &BarCommand,
    ) -> Result<Option<BarStatesMap>, ErrorReply> {
        let Some(outputs) = self.command_outputs(command.monitors()) else {
            return Ok(None);
        };
        let selector = BarSelector::new(vec![command.name().to_string()], outputs);
        let verb = match command.verb() {
            ScriptVerb::Show => BarVerb::Show,
            ScriptVerb::Hide => BarVerb::Hide,
            ScriptVerb::Toggle => BarVerb::Toggle,
        };
        self.plan_bars(verb, &selector).map(Some)
    }

    /// The output names a command acts on, none meaning every output; `None` when it acts on the
    /// focused output and there is no focused output.
    fn command_outputs(&self, monitors: Option<&BarMonitors>) -> Option<Vec<String>> {
        match monitors {
            Some(BarMonitors::All) => Some(Vec::new()),
            Some(BarMonitors::Named(names)) => Some(names.clone()),
            Some(BarMonitors::Focused) | None => self
                .hub()
                .get_monitor_infos()
                .iter()
                .find(|monitor| monitor.is_focused())
                .map(|monitor| vec![monitor.name().to_string()]),
        }
    }

    /// Shows `reason` as the error of the module `origin`, the way a module that fails to run
    /// is shown. A module that is gone has nothing to show it on.
    fn record_origin_error(&self, origin: ModuleId, reason: String) {
        let registry = &self.registry;
        let Some(key) = registry.module_keys().get(&origin).cloned() else {
            return;
        };
        self.record_module_error(ModuleSite::new(registry.parent_of(origin), key), reason);
    }
}
