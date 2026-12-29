//! What the application does with the bar commands modules send: the same planning as
//! `cranky bar`, with a failure shown as an error of the module that asked.

use super::CrankyApp;
use super::bars::BarWorld;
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
    /// Carries out the commands that need the display, in order: a dismissal key hiding a bar, a
    /// module asking to show, hide or toggle one, or a notification request that keeps its order.
    /// Any other command is left alone.
    pub(super) fn run_display_commands(
        &mut self,
        commands: Vec<UiCommand>,
        display: &mut impl DisplayServerPort,
    ) {
        for command in commands {
            self.run_display_command(command, display);
        }
    }

    /// Carries out one command that needs the display.
    fn run_display_command(&mut self, command: UiCommand, display: &mut impl DisplayServerPort) {
        match command {
            UiCommand::Notifications(request) => self.send_in_order(request, display),
            UiCommand::HideBar(site) => self.hide_bar_at(&site, display),
            UiCommand::Bar { command, origin } => {
                self.run_module_bar_command((&command, origin), display);
            }
            _ => {}
        }
    }

    /// Plans `command` and applies it, or records why it names nothing as an error of `origin`.
    fn run_module_bar_command(
        &mut self,
        (command, origin): (&BarCommand, ModuleId),
        display: &mut impl DisplayServerPort,
    ) {
        match self.plan_module_bar_command(command) {
            Ok(states) => self.apply_bar_states(states, display),
            Err(error) => self.record_origin_error(origin, error.message().to_string()),
        }
    }

    /// What `command` does to the bars.
    fn plan_module_bar_command(&self, command: &BarCommand) -> Result<BarStatesMap, ErrorReply> {
        let outputs = self.command_outputs(command);
        let selector = BarSelector::new(vec![command.name().to_string()], outputs);
        let verb = match command.verb() {
            ScriptVerb::Show => BarVerb::Show,
            ScriptVerb::Hide => BarVerb::Hide,
            ScriptVerb::Toggle => BarVerb::Toggle,
        };
        self.plan_bars(verb, &selector)
    }

    /// The output names `command` acts on, none meaning every output.
    fn command_outputs(&self, command: &BarCommand) -> Vec<String> {
        match command.monitors() {
            Some(BarMonitors::All) => Vec::new(),
            Some(BarMonitors::Named(names)) => names.clone(),
            Some(BarMonitors::Focused) | None => self.focused_outputs(command.name()),
        }
    }

    /// The focused output when the bar `name` is on it; otherwise none, meaning every output,
    /// because a command aimed at a focused output that cannot take it must still act.
    fn focused_outputs(&self, name: &str) -> Vec<String> {
        let placed = self.bar_outputs(name);
        let focused = self.focused_output();
        if let Some(output) = focused.as_ref().filter(|output| placed.contains(output)) {
            return vec![output.clone()];
        }
        // A bar the config lacks, or one on no output, has nothing to fall back to.
        if !placed.is_empty() {
            log_focus_fallback(name, focused.as_deref());
        }
        Vec::new()
    }

    /// The names of the existing outputs the bar `name` is placed on.
    fn bar_outputs(&self, name: &str) -> Vec<String> {
        let outputs = self.known_outputs();
        let current = self.holds.overlaid(self.hub().bars_rx().borrow().clone());
        BarWorld::new(self.read_model.config(), &outputs, &current).outputs_of(name)
    }

    /// The name of the focused output, when one is known.
    fn focused_output(&self) -> Option<String> {
        let monitors = self.hub().get_monitor_infos();
        let focused = monitors.iter().find(|monitor| monitor.is_focused());
        focused.map(|monitor| monitor.name().to_string())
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

/// Logs that a command on the bar `bar`, aimed at the focused output, acts on every output of
/// the bar instead, and why. Out of line to keep its caller under `cognitive_complexity`.
fn log_focus_fallback(bar: &str, focused: Option<&str>) {
    let reason = focused.map_or(
        "no output is known to be focused",
        |_| "the bar is not on the focused output",
    );
    tracing::debug!(
        bar,
        reason,
        "bar command aimed at the focused output acts on every output of the bar"
    );
}
