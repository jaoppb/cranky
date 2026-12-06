//! What the application does with a command a client sent over the control socket.

use super::CrankyApp;
use crate::adapters::wayland::ports::DisplayServerPort;
use crate::app::commands::SystemCommand;
use crate::features::control::domain::{ControlCommand, ControlRequest, ErrorCode, ErrorReply};
use crate::features::render::styling::domain::StyleSheetName;
use crate::shared::primitives::ModuleName;
use std::collections::HashSet;
use tokio::sync::mpsc;

/// The style sheet every module depends on; reloading it reloads every module.
const BASE_SHEET: &str = "base";

impl<
    R: crate::features::module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: crate::shared::canvas::ports::canvas::CanvasFactory + 'static,
    LS: crate::features::module_runtime::ports::LayoutEventSender + 'static,
    DS: crate::features::render::layout_engine::domain::DisplayCommandSender + 'static,
    US: crate::features::render::vdom::domain::UiCommandSender + 'static,
    Snd: crate::features::module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Takes the commands clients send over the control socket from `requests`.
    pub(crate) fn set_control_requests(&mut self, requests: mpsc::Receiver<ControlRequest>) {
        self.control_rx = Some(requests);
    }

    /// Validates the command of `request` against what is loaded and answers the client; when it
    /// is valid, carries it out after the answer, and renders once if a module reloaded.
    pub(super) fn handle_control_request(
        &mut self,
        request: ControlRequest,
        display: &mut impl DisplayServerPort,
    ) {
        let (command, reply) = request.into_parts();
        let planned = self.plan_control(&command);
        let _ = reply.send(planned.as_ref().map(|_commands| ()).map_err(Clone::clone));
        let Ok(commands) = planned else {
            return;
        };
        let deps = self.deps.clone();
        let mut needs_render = false;
        for system_command in commands {
            needs_render |= self.apply_system_command(system_command, &deps);
        }
        if needs_render {
            let _ = display.render_all(&self.read_model, &self.layout_senders);
        }
    }

    /// The system commands that carry out `command`, or the reason it names nothing loaded.
    fn plan_control(&self, command: &ControlCommand) -> Result<Vec<SystemCommand>, ErrorReply> {
        match command {
            ControlCommand::ModuleReload(None) => Ok(self.reload_every_module_commands()),
            ControlCommand::ModuleReload(Some(name)) => self.reload_module_commands(name),
            ControlCommand::StyleReload(None) => self.reload_style_commands(BASE_SHEET),
            ControlCommand::StyleReload(Some(name)) => self.reload_style_commands(name),
        }
    }

    /// One reload per distinct loaded module name.
    fn reload_every_module_commands(&self) -> Vec<SystemCommand> {
        let mut seen = HashSet::new();
        self.read_model
            .module_names
            .values()
            .filter(|name| seen.insert(name.as_str().to_string()))
            .map(|name| SystemCommand::ReloadModule(name.clone()))
            .collect()
    }

    /// The reload of the module called `name`, when one is loaded.
    fn reload_module_commands(&self, name: &str) -> Result<Vec<SystemCommand>, ErrorReply> {
        let loaded = self
            .read_model
            .module_names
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
