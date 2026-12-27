//! What both engines share of `ui.action.notifications` and `sys.notifications`: the reading of
//! the verb and of what a script passed with it, and the queue the `sys` functions fill.
use cranky_events::state::notifications::{
    DEFAULT_ACTION, DoNotDisturb, Invocation, NotificationRequest,
};
use cranky_primitives::numeric::f64_to_i64;
use std::sync::{Arc, Mutex};

/// A value a script passed after the verb, as far as the verbs tell values apart.
#[derive(Clone, PartialEq)]
pub(in crate::adapters) enum Argument {
    /// `nil` in Lua, `()` in Rhai: the same as passing nothing.
    Nothing,
    Number(f64),
    Boolean(bool),
    Text(String),
    Other,
}

/// Text a script passes can be the key of an action, so only its length is printed.
impl std::fmt::Debug for Argument {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Nothing => formatter.write_str("Nothing"),
            Self::Number(number) => write!(formatter, "Number({number})"),
            Self::Boolean(flag) => write!(formatter, "Boolean({flag})"),
            Self::Text(text) => write!(formatter, "Text({} bytes)", text.len()),
            Self::Other => formatter.write_str("Other"),
        }
    }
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
        "dismiss" | "clear" | "toggle_dnd" | "mark_read" | "invoke" => {
            code_request(verb, arguments)
        }
        other => Err(format!(
            "unknown notifications verb {other:?}: use \"dismiss\", \"clear\", \"toggle_dnd\", \
             \"mark_read\" or \"invoke\""
        )),
    }
}

/// The request `sys.notifications.<verb>(...)` queues.
///
/// # Errors
///
/// A message saying what the verb takes, for an unknown verb, a `dismiss` without an id, a
/// `set_dnd` without a boolean, an `invoke` without an id or with a key that is not a string, and
/// anything passed to the others.
pub(in crate::adapters) fn code_request(
    verb: &str,
    arguments: &[Argument],
) -> Result<NotificationRequest, String> {
    let arguments = match arguments {
        [Argument::Nothing] => &[],
        other => other,
    };
    match (verb, arguments) {
        ("dismiss", [id]) => entry_id(id).map(NotificationRequest::Dismiss),
        ("invoke", arguments) => invoke_request(arguments),
        ("dismiss", _) => Err("notifications dismiss takes one id".into()),
        ("set_dnd", [Argument::Boolean(active)]) => {
            Ok(NotificationRequest::SetDnd(DoNotDisturb::from(*active)))
        }
        ("set_dnd", _) => Err("notifications set_dnd takes one boolean".into()),
        (_, []) => bare_request(verb),
        _ => Err(format!("notifications {verb} takes no argument")),
    }
}

/// The request to run the action an `invoke` names, the default one when it names none.
fn invoke_request(arguments: &[Argument]) -> Result<NotificationRequest, String> {
    let (id, key) = match arguments {
        [id] | [id, Argument::Nothing] => (id, DEFAULT_ACTION),
        [id, Argument::Text(key)] => (id, key.as_str()),
        _ => return Err("notifications invoke takes one id and, at most, a key string".into()),
    };
    let invocation = Invocation::new(entry_id(id)?, key.to_owned());
    Ok(NotificationRequest::Invoke(invocation))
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
fn entry_id(argument: &Argument) -> Result<u32, String> {
    let wanted = || format!("a notification id is a whole number from 0 to {}", u32::MAX);
    let &Argument::Number(number) = argument else {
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
            assert!(dismiss(argument.clone()).is_err(), "{argument:?}");
        }
    }

    fn invoke(arguments: &[Argument]) -> Result<NotificationRequest, String> {
        code_request("invoke", arguments)
    }

    fn invocation(key: &str) -> NotificationRequest {
        NotificationRequest::Invoke(Invocation::new(7, key.into()))
    }

    #[test]
    fn test_an_invoke_without_a_key_runs_the_default_action() {
        let id = Argument::Number(7.0);
        assert_eq!(invoke(std::slice::from_ref(&id)), Ok(invocation("default")));
        let unnamed = [id.clone(), Argument::Nothing];
        assert_eq!(invoke(&unnamed), Ok(invocation("default")));
        let named = |key: &str| [id.clone(), Argument::Text(key.into())];
        assert_eq!(invoke(&named("reply")), Ok(invocation("reply")));
        assert_eq!(invoke(&named("")), Ok(invocation("")));
    }

    #[test]
    fn test_an_invoke_takes_an_id_and_a_key_string_only() {
        let id = || Argument::Number(7.0);
        let cases = [
            vec![],
            vec![Argument::Nothing],
            vec![Argument::Text("7".into())],
            vec![id(), Argument::Number(1.0)],
            vec![id(), Argument::Boolean(true)],
            vec![id(), Argument::Other],
            vec![id(), Argument::Text("reply".into()), Argument::Nothing],
        ];
        for arguments in cases {
            assert!(invoke(&arguments).is_err(), "{arguments:?}");
        }
    }

    #[test]
    fn test_no_debug_output_prints_a_text_argument() {
        let printed = format!("{:?}", Argument::Text("zq-key".into()));
        assert!(!printed.contains("zq-key"), "{printed}");
    }

    #[test]
    fn test_set_dnd_is_no_click_action() {
        let arguments = [Argument::Boolean(true)];
        assert!(action_request("set_dnd", &arguments).is_err());
        assert!(code_request("set_dnd", &arguments).is_ok());
    }
}
