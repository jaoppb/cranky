//! What both engines share of `ui.action.notifications` and `sys.notifications`: the reading of
//! the verb and of what a script passed with it, and the queue the `sys` functions fill.
use cranky_events::state::notifications::{DoNotDisturb, NotificationRequest};
use cranky_primitives::numeric::f64_to_i64;
use std::sync::{Arc, Mutex};

/// A value a script passed after the verb, as far as the verbs tell values apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::adapters) enum Argument {
    /// `nil` in Lua, `()` in Rhai: the same as passing nothing.
    Nothing,
    Number(f64),
    Boolean(bool),
    Other,
}

/// The request `ui.action.notifications(verb, ...)` asks for on a click.
///
/// # Errors
///
/// As [`code_request`], and for `set_dnd`, which only `sys.notifications` has.
pub(in crate::adapters) fn action_request(
    verb: &str,
    arguments: &[Argument],
) -> Result<NotificationRequest, String> {
    match verb {
        "dismiss" | "clear" | "toggle_dnd" | "mark_read" => code_request(verb, arguments),
        other => Err(format!(
            "unknown notifications verb {other:?}: use \"dismiss\", \"clear\", \"toggle_dnd\" or \
             \"mark_read\""
        )),
    }
}

/// The request `sys.notifications.<verb>(...)` queues.
///
/// # Errors
///
/// A message saying what the verb takes, for an unknown verb, a `dismiss` without an id, a
/// `set_dnd` without a boolean, and anything passed to the others.
pub(in crate::adapters) fn code_request(
    verb: &str,
    arguments: &[Argument],
) -> Result<NotificationRequest, String> {
    let arguments = match arguments {
        [Argument::Nothing] => &[],
        other => other,
    };
    match (verb, arguments) {
        ("dismiss", [id]) => entry_id(*id).map(NotificationRequest::Dismiss),
        ("dismiss", _) => Err("notifications dismiss takes one id".into()),
        ("set_dnd", [Argument::Boolean(active)]) => {
            Ok(NotificationRequest::SetDnd(DoNotDisturb::from(*active)))
        }
        ("set_dnd", _) => Err("notifications set_dnd takes one boolean".into()),
        (_, []) => bare_request(verb),
        _ => Err(format!("notifications {verb} takes no argument")),
    }
}

/// The request of a verb that takes nothing.
fn bare_request(verb: &str) -> Result<NotificationRequest, String> {
    match verb {
        "clear" => Ok(NotificationRequest::Clear),
        "toggle_dnd" => Ok(NotificationRequest::ToggleDnd),
        "mark_read" => Ok(NotificationRequest::MarkRead),
        other => Err(format!("unknown notifications verb {other:?}")),
    }
}

/// The id `argument` is: a whole number an entry can have.
fn entry_id(argument: Argument) -> Result<u32, String> {
    let wanted = || format!("a notification id is a whole number from 0 to {}", u32::MAX);
    let Argument::Number(number) = argument else {
        return Err(wanted());
    };
    if number.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&number) {
        return Err(wanted());
    }
    u32::try_from(f64_to_i64(number)).map_err(|_| wanted())
}

/// The requests a script queued with `sys.notifications` and its module has not taken yet.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct NotificationOutbox {
    queued: Arc<Mutex<Vec<NotificationRequest>>>,
}

impl NotificationOutbox {
    /// Queues what `verb` asks for with `arguments`.
    ///
    /// # Errors
    ///
    /// As [`code_request`], and then nothing is queued.
    pub(in crate::adapters) fn push(
        &self,
        verb: &str,
        arguments: &[Argument],
    ) -> Result<(), String> {
        let request = code_request(verb, arguments)?;
        self.locked().push(request);
        Ok(())
    }

    /// Hands over what is queued, leaving nothing.
    pub(in crate::adapters) fn take(&self) -> Vec<NotificationRequest> {
        std::mem::take(&mut *self.locked())
    }

    /// The queue, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Vec<NotificationRequest>> {
        self.queued
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dismiss(argument: Argument) -> Result<NotificationRequest, String> {
        code_request("dismiss", &[argument])
    }

    #[test]
    fn test_the_bounds_of_an_id_are_ids() {
        for (number, id) in [(0.0, 0), (7.0, 7), (4_294_967_295.0, u32::MAX)] {
            assert_eq!(
                dismiss(Argument::Number(number)),
                Ok(NotificationRequest::Dismiss(id))
            );
        }
    }

    #[test]
    fn test_what_no_entry_can_have_is_not_an_id() {
        let numbers = [-1.0, 7.5, 4_294_967_296.0, f64::NAN, f64::INFINITY];
        let others = [Argument::Boolean(true), Argument::Other, Argument::Nothing];
        for argument in numbers.map(Argument::Number).into_iter().chain(others) {
            assert!(dismiss(argument).is_err(), "{argument:?}");
        }
    }

    #[test]
    fn test_set_dnd_is_no_click_action() {
        let arguments = [Argument::Boolean(true)];
        assert!(action_request("set_dnd", &arguments).is_err());
        assert!(code_request("set_dnd", &arguments).is_ok());
    }
}
