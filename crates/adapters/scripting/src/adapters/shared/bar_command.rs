//! What both engines share of `ui.action.bar` and `sys.bar`: reading the verb and the monitor
//! option a script wrote, the queue `sys.bar` fills, and the table an action is handed over as.
use cranky_render::vdom::domain::{BarCommand, BarMonitors, BarVerb};
use std::sync::{Arc, Mutex};

/// The `opts.monitor` a script wrote: an output name or `"all"`, or a list of output names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::adapters) enum MonitorOption {
    One(String),
    Many(Vec<String>),
}

impl MonitorOption {
    /// The outputs it names: `"all"` is every output, and an output literally called `all` is
    /// addressed as a one-element list.
    fn into_monitors(self) -> BarMonitors {
        match self {
            Self::One(name) if name == "all" => BarMonitors::All,
            Self::One(name) => BarMonitors::Named(vec![name]),
            Self::Many(names) => BarMonitors::Named(names),
        }
    }
}

/// The verb `name` spells, or why it is not one.
pub(in crate::adapters) fn verb_named(name: &str) -> Result<BarVerb, String> {
    match name {
        "show" => Ok(BarVerb::Show),
        "hide" => Ok(BarVerb::Hide),
        "toggle" => Ok(BarVerb::Toggle),
        other => Err(format!(
            "unknown bar verb {other:?}: use \"show\", \"hide\" or \"toggle\""
        )),
    }
}

/// The command `verb` applying to the bar `name` on the outputs `monitor` names, when it does.
pub(in crate::adapters) fn command_from(
    verb: &str,
    name: String,
    monitor: Option<MonitorOption>,
) -> Result<BarCommand, String> {
    let monitors = monitor.map(MonitorOption::into_monitors);
    Ok(BarCommand::new(verb_named(verb)?, name, monitors))
}

/// The bar commands a script queued with `sys.bar` and its module has not taken yet.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct BarOutbox {
    queued: Arc<Mutex<Vec<BarCommand>>>,
}

impl BarOutbox {
    /// Queues `command`, acting on the focused output when it names none.
    pub(in crate::adapters) fn push(&self, command: BarCommand) {
        let command = command.or_monitors(BarMonitors::Focused);
        self.locked().push(command);
    }

    /// Hands over what is queued, leaving nothing.
    pub(in crate::adapters) fn take(&self) -> Vec<BarCommand> {
        std::mem::take(&mut *self.locked())
    }

    /// The queue, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Vec<BarCommand>> {
        self.queued
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monitor_option_all_is_every_output_but_a_list_of_all_is_an_output() {
        let one = |name: &str| MonitorOption::One(name.into());
        assert_eq!(one("all").into_monitors(), BarMonitors::All);
        assert_eq!(
            one("DP-1").into_monitors(),
            BarMonitors::Named(vec!["DP-1".into()])
        );
        let list = MonitorOption::Many(vec!["all".into()]);
        assert_eq!(list.into_monitors(), BarMonitors::Named(vec!["all".into()]));
    }

    #[test]
    fn test_unknown_verb_is_refused_with_the_accepted_ones() {
        assert_eq!(verb_named("toggle"), Ok(BarVerb::Toggle));
        let error = verb_named("open").unwrap_err();
        assert!(
            error.contains("\"open\"") && error.contains("toggle"),
            "{error}"
        );
    }

    #[test]
    fn test_outbox_defaults_to_the_focused_output_and_empties_when_taken() {
        let outbox = BarOutbox::default();
        outbox.push(BarCommand::new(BarVerb::Hide, "quick".into(), None));
        let named = BarCommand::new(BarVerb::Show, "q".into(), Some(BarMonitors::All));
        outbox.push(named.clone());
        let taken = outbox.take();
        assert_eq!(taken.len(), 2);
        assert_eq!(
            taken.first().and_then(BarCommand::monitors),
            Some(&BarMonitors::Focused)
        );
        assert_eq!(taken.get(1), Some(&named));
        assert_eq!(outbox.take(), Vec::new());
    }
}
