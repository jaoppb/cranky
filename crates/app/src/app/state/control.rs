//! What the application does with a command a client sent over the control socket.

use super::CrankyApp;
use super::bars::BarWorld;
use super::holds::is_measured;
use crate::app::commands::SystemCommand;
use crate::app::saved_data;
use cranky_config::domain::Visibility;
use cranky_control::domain::{
    BarSelector, BarVerb, ClearTarget, ControlCommand, ControlRequest, ErrorCode, ErrorReply, Reply,
};
use cranky_control::instances::{Answer, ModuleInstance, ModuleRole};
use cranky_control::messages::ControlEvent;
use cranky_events::signals::{BarSite, BarStatesMap};
use cranky_events::state::notification_command::NotificationCommand;
use cranky_primitives::MonitorId;
use cranky_primitives::{ModuleId, ModuleKey, ModuleName};
use cranky_render::styling::domain::StyleSheetName;
use cranky_store::domain::OwnerName;
use cranky_store::ports::Store;
use cranky_wayland::ports::DisplayServerPort;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, oneshot};

/// The style sheet every module depends on; reloading it reloads every module.
const BASE_SHEET: &str = "base";

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Clears the saved data of `store`, the one the modules and services write to.
    pub(crate) fn set_store(&mut self, store: Arc<dyn Store>) {
        self.store = store;
    }

    /// Takes the commands clients send over the control socket from `requests`.
    pub(crate) fn set_control_requests(&mut self, requests: mpsc::Receiver<ControlRequest>) {
        self.control_rx = Some(requests);
    }

    /// Serves the clients of the control socket: takes their commands from the first of `channels`
    /// and sends the events they subscribed to through the second.
    pub(crate) fn set_control(
        &mut self,
        channels: (
            mpsc::Receiver<ControlRequest>,
            broadcast::Sender<ControlEvent>,
        ),
    ) {
        self.set_control_requests(channels.0);
        self.set_control_events(channels.1);
    }

    /// Sends the events of this app to the clients subscribed over the control socket through
    /// `events`.
    pub(crate) fn set_control_events(&mut self, events: broadcast::Sender<ControlEvent>) {
        self.control_events = Some(events);
    }

    /// Validates the command of `request` against what is loaded and answers the client; when it
    /// is valid, carries it out after the answer, and renders once if a module reloaded.
    pub(super) fn handle_control_request(
        &mut self,
        request: ControlRequest,
        display: &mut impl DisplayServerPort,
    ) {
        let (command, reply) = request.into_parts();
        match &command {
            ControlCommand::Notifications(NotificationCommand::Invoke(order)) => {
                self.order_in_turn((order.clone(), reply), display);
            }
            ControlCommand::ModuleInstances => {
                let _ = reply.send(Ok(Answer::Instances(self.module_instances())));
            }
            ControlCommand::ModuleStats(name) => {
                let _ = reply.send(self.module_stats(name.as_deref()));
            }
            // The control thread orders the other ones of the notification service itself; one
            // that got here is dropped, which tells the client.
            ControlCommand::Notifications(_) => {}
            ControlCommand::StoreClear(target) => self.store_clear((target, reply), display),
            ControlCommand::Surface(verb, selector) | ControlCommand::Bar(verb, selector) => {
                let planned = self.plan_bars(*verb, selector);
                answer(reply, &planned);
                let _ = planned.map(|states| self.apply_bar_states(states, display));
            }
            _ => {
                let planned = self.plan_control(&command);
                answer(reply, &planned);
                let _ = planned.map(|commands| self.carry_out(commands, display));
            }
        }
    }

    /// Hides the bar at `site`, as `cranky bar hide` would have: a key a bar's `dismiss` lists
    /// asked for it. A site the config or the outputs no longer have changes nothing.
    pub(super) fn hide_bar_at(&mut self, site: &BarSite, display: &mut impl DisplayServerPort) {
        let selector = BarSelector::new(
            vec![site.bar().as_str().to_string()],
            vec![site.output().as_str().to_string()],
        );
        let Ok(states) = self.plan_bars(BarVerb::Hide, &selector) else {
            return;
        };
        self.apply_bar_states(states, display);
    }

    /// Runs `commands`, and renders once if any of them reloaded a module.
    fn carry_out(&mut self, commands: Vec<SystemCommand>, display: &mut impl DisplayServerPort) {
        let deps = self.deps.clone();
        let mut needs_render = false;
        for system_command in commands {
            needs_render |= self.apply_system_command(system_command, &deps);
        }
        if needs_render {
            let _ = display.render_all(&self.read_model, &self.layout_senders);
        }
    }

    /// Publishes `states` and lets the display server map and unmap the bars at once.
    pub(super) fn apply_bar_states(
        &mut self,
        states: BarStatesMap,
        display: &mut impl DisplayServerPort,
    ) {
        self.publish_bar_states(states);
        let _ = display.dispatch_pending();
        let _ = display.flush();
    }

    /// Clears the saved data of `target`, answers, then reloads the modules of the owners
    /// emptied. A client that was told `busy` has dropped its end, so nothing is deleted for it.
    fn store_clear(
        &mut self,
        (target, reply): (&ClearTarget, oneshot::Sender<Reply>),
        display: &mut impl DisplayServerPort,
    ) {
        if reply.is_closed() {
            return;
        }
        match saved_data::clear(self.store.as_ref(), target) {
            Ok(clearing) => {
                let commands = self.reloads_of(clearing.emptied());
                let _ = reply.send(Ok(Answer::Cleared(clearing.into_report())));
                self.carry_out(commands, display);
            }
            Err(error) => {
                let refused = ErrorReply::new(ErrorCode::BadRequest, error.to_string());
                let _ = reply.send(Err(refused));
            }
        }
    }

    /// The reloads of the loaded modules called like one of `owners`.
    fn reloads_of(&self, owners: &BTreeSet<OwnerName>) -> Vec<SystemCommand> {
        owners
            .iter()
            .filter_map(|owner| self.reload_module_commands(owner.as_str()).ok())
            .flatten()
            .collect()
    }

    /// The outputs Wayland announced, sorted so a plan does not depend on the map order.
    pub(super) fn known_outputs(&self) -> Vec<MonitorId> {
        let mut outputs: Vec<MonitorId> = self
            .hub()
            .monitor_scales_rx()
            .borrow()
            .keys()
            .cloned()
            .collect();
        outputs.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        outputs
    }

    /// What `verb` does to the bars `selector` names, or why it names nothing.
    pub(super) fn plan_bars(
        &self,
        verb: BarVerb,
        selector: &BarSelector,
    ) -> Result<BarStatesMap, ErrorReply> {
        let outputs = self.known_outputs();
        let current = self.planned_states();
        BarWorld::new(self.read_model.config(), &outputs, &current).plan(verb, selector)
    }

    /// Brings the published bar states in line with the config and the outputs that exist.
    pub(super) fn reconcile_bar_states(&mut self) {
        let outputs = self.known_outputs();
        let current = self.planned_states();
        let states = BarWorld::new(self.read_model.config(), &outputs, &current).reconcile();
        self.publish_bar_states(states);
    }

    /// The published states with the held shows laid over them: what a command is planned
    /// against.
    fn planned_states(&self) -> BarStatesMap {
        let published = self.hub().bars_rx().borrow().clone();
        self.holds.overlaid(published)
    }

    /// Publishes `states`, holding the surfaces that need their content measured before they are
    /// shown: they stay hidden until it is (see [`Self::advance_holds`]).
    ///
    /// Every change to which bars are shown goes through here.
    pub(super) fn publish_bar_states(&mut self, mut states: BarStatesMap) {
        let published = self.hub().bars_rx().borrow().clone();
        let (config, hub) = (self.read_model.config(), self.deps.handles().hub());
        let measured = |site: &BarSite| is_measured((config, hub), site);
        self.holds.admit(&mut states, (&published, measured));
        self.send_bar_states(states);
    }

    /// Publishes `states` as the state of every bar, waking the readers only when it changed.
    pub(super) fn send_bar_states(&self, states: BarStatesMap) {
        let mut changes = Vec::new();
        self.hub().bars_tx().send_if_modified(|published| {
            changes = visibility_events(published, &states);
            replace_if_different(published, states)
        });
        let Some(events) = &self.control_events else {
            return;
        };
        for event in changes {
            // No subscriber is not a failure.
            let _ = events.send(event);
        }
    }

    /// The system commands that carry out `command`, or the reason it names nothing loaded.
    fn plan_control(&self, command: &ControlCommand) -> Result<Vec<SystemCommand>, ErrorReply> {
        match command {
            ControlCommand::ModuleInstances
            | ControlCommand::ModuleStats(_)
            | ControlCommand::Surface(..)
            | ControlCommand::Bar(..)
            | ControlCommand::Notifications(_)
            | ControlCommand::StoreClear(_) => Ok(Vec::new()),
            ControlCommand::ModuleReload(None) => Ok(self.reload_every_module_commands()),
            ControlCommand::ModuleReload(Some(name)) => self.reload_module_commands(name),
            ControlCommand::StyleReload(None) => self.reload_style_commands(BASE_SHEET),
            ControlCommand::StyleReload(Some(name)) => self.reload_style_commands(name),
        }
    }

    /// Every running module instance, with the outputs it has a size on, by bar then module.
    fn module_instances(&self) -> Vec<ModuleInstance> {
        let mut instances: Vec<ModuleInstance> = self
            .read_model
            .module_keys()
            .iter()
            .map(|(id, key)| self.module_instance(*id, key))
            .collect();
        instances.sort_by_key(|instance| (instance.name(), instance.outputs().to_vec()));
        instances
    }

    /// The instance the module `id`, known by `key`, runs as.
    fn module_instance(&self, id: ModuleId, key: &ModuleKey) -> ModuleInstance {
        let model = &self.read_model;
        let mut outputs: Vec<String> = model
            .module_sizes()
            .iter()
            .filter(|(_monitor, sizes)| sizes.contains_key(&id))
            .map(|(monitor, _sizes)| monitor.as_str().to_owned())
            .collect();
        outputs.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        let root = (key.bar().clone(), key.variant().clone());
        let role = if model.root_modules().get(&root) == Some(&id) {
            ModuleRole::Root
        } else {
            ModuleRole::Placed
        };
        ModuleInstance::new(key.bar().as_str(), key.name().as_str(), role)
            .in_variant(key.variant().to_string())
            .rendered_on(outputs)
    }

    /// One reload per distinct loaded module name.
    fn reload_every_module_commands(&self) -> Vec<SystemCommand> {
        let mut seen = HashSet::new();
        self.read_model
            .module_names()
            .values()
            .filter(|name| seen.insert(name.as_str().to_string()))
            .map(|name| SystemCommand::ReloadModule(name.clone()))
            .collect()
    }

    /// The reload of the module called `name`, when one is loaded.
    fn reload_module_commands(&self, name: &str) -> Result<Vec<SystemCommand>, ErrorReply> {
        let loaded = self
            .read_model
            .module_names()
            .values()
            .any(|module| module.as_str() == name);
        if !loaded {
            return Err(ErrorReply::new(
                ErrorCode::UnknownModule,
                format!("no module called {name:?} is loaded"),
            ));
        }
        Ok(vec![SystemCommand::ReloadModule(ModuleName::new(name))])
    }

    /// The reload of the style sheet called `name`, when it is `base` or a loaded module uses
    /// it.
    fn reload_style_commands(&self, name: &str) -> Result<Vec<SystemCommand>, ErrorReply> {
        let unknown = || {
            ErrorReply::new(
                ErrorCode::UnknownStyle,
                format!("no loaded module uses a style sheet called {name:?}"),
            )
        };
        let sheet = StyleSheetName::new(name).map_err(|_invalid| unknown())?;
        if sheet.as_str() != BASE_SHEET && self.registry.modules_using_style(&sheet).is_empty() {
            return Err(unknown());
        }
        Ok(vec![SystemCommand::ReloadStyle(sheet)])
    }
}

/// Answers the client with `Done` when `planned` stands, else with its error.
fn answer<T>(reply: oneshot::Sender<Reply>, planned: &Result<T, ErrorReply>) {
    let _ = reply.send(
        planned
            .as_ref()
            .map(|_planned| Answer::Done)
            .map_err(Clone::clone),
    );
}

/// Makes `published` equal `states`, and says whether that changed it.
fn replace_if_different(published: &mut BarStatesMap, states: BarStatesMap) -> bool {
    if *published == states {
        return false;
    }
    *published = states;
    true
}

/// The events for the bars whose visibility differs between `before` and `after`, in bar and
/// output order; a bar that appears or disappears with its output is not one.
fn visibility_events(before: &BarStatesMap, after: &BarStatesMap) -> Vec<ControlEvent> {
    let mut changed: Vec<(&BarSite, Visibility)> = after
        .iter()
        .filter_map(|(site, state)| {
            let old = before.get(site)?;
            (old.visibility() != state.visibility()).then_some((site, state.visibility()))
        })
        .collect();
    changed.sort_by(|left, right| {
        (left.0.bar().as_str(), left.0.output().as_str())
            .cmp(&(right.0.bar().as_str(), right.0.output().as_str()))
    });
    changed
        .into_iter()
        .map(|(site, visibility)| ControlEvent::BarVisibility {
            bar: site.bar().as_str().to_owned(),
            output: site.output().as_str().to_owned(),
            visible: visibility == Visibility::Shown,
        })
        .collect()
}
