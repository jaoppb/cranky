use super::Reply;
use tokio::sync::oneshot;

/// A command for the running bar; each is a command line verb of `cranky`.
///
/// A name that is `None` means everything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlCommand {
    /// `cranky module reload [<name>]`.
    ModuleReload(Option<String>),
    /// `cranky style reload [<name>]`.
    StyleReload(Option<String>),
}

impl ControlCommand {
    /// The `cmd` of the wire request: `<noun>.<verb>`, as the command line spells it.
    #[must_use]
    pub const fn wire_name(&self) -> &'static str {
        match self {
            Self::ModuleReload(_) => "module.reload",
            Self::StyleReload(_) => "style.reload",
        }
    }

    /// The command that goes by the wire name `cmd`, with the target `name` from the request's
    /// arguments; `None` when `cmd` is not a command this version knows.
    #[must_use]
    pub fn from_wire(cmd: &str, name: Option<String>) -> Option<Self> {
        match cmd {
            "module.reload" => Some(Self::ModuleReload(name)),
            "style.reload" => Some(Self::StyleReload(name)),
            _ => None,
        }
    }

    /// The target the command names, if it names one.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::ModuleReload(name) | Self::StyleReload(name) => name.as_deref(),
        }
    }
}

/// A command received on the socket, with where the bar answers it.
///
/// The bar validates the command against what it has loaded, answers through `reply`, and only
/// then carries it out, so a client is never kept waiting for the work itself.
#[derive(Debug)]
pub struct ControlRequest {
    command: ControlCommand,
    reply: oneshot::Sender<Reply>,
}

impl ControlRequest {
    /// A request for `command`, answered through `reply`.
    #[must_use]
    pub const fn new(command: ControlCommand, reply: oneshot::Sender<Reply>) -> Self {
        Self { command, reply }
    }

    /// Splits the request into the command and the sender of its answer.
    #[must_use]
    pub fn into_parts(self) -> (ControlCommand, oneshot::Sender<Reply>) {
        (self.command, self.reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_wire_name_maps_back_to_its_command() {
        let command = ControlCommand::StyleReload(Some("bar".to_string()));
        let parsed = ControlCommand::from_wire(command.wire_name(), Some("bar".to_string()));
        assert_eq!(parsed, Some(command));
        assert_eq!(
            ControlCommand::from_wire("module.reload", None),
            Some(ControlCommand::ModuleReload(None))
        );
    }

    #[test]
    fn test_an_unknown_wire_name_is_no_command() {
        assert_eq!(ControlCommand::from_wire("bar.hide", None), None);
    }

    #[test]
    fn test_name_is_the_target_of_either_command() {
        assert_eq!(ControlCommand::ModuleReload(None).name(), None);
        assert_eq!(
            ControlCommand::StyleReload(Some("bar".to_string())).name(),
            Some("bar")
        );
    }
}
