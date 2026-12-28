//! What both engines share of `ui.action.systray_menu` and `sys.systray`: the reading of the verb
//! and the entry id, and the slot `sys.systray.close_menu` fills.
use super::notifications::Argument;
use cranky_events::state::systray::{MenuEntryId, MenuRequest};
use cranky_primitives::numeric::f64_to_i64;
use std::sync::{Arc, Mutex, PoisonError};

/// The request `ui.action.systray_menu(verb, ...)` asks for on a click.
///
/// # Errors
///
/// A message saying what the verb takes, for an unknown verb, an `activate` or `open` without a
/// whole number as its id, and anything passed to `close`.
pub(in crate::adapters) fn menu_request(
    verb: &str,
    arguments: &[Argument],
) -> Result<MenuRequest, String> {
    match (verb, arguments) {
        ("activate", [id]) => entry_id(id).map(MenuRequest::Activate),
        ("open", [id]) => entry_id(id).map(MenuRequest::Open),
        ("close", [] | [Argument::Nothing]) => Ok(MenuRequest::Close),
        ("activate" | "open", _) => Err(format!("systray_menu {verb} takes one entry id")),
        ("close", _) => Err("systray_menu close takes no argument".into()),
        (other, _) => Err(format!(
            "unknown systray_menu verb {other:?}: use \"activate\", \"open\" or \"close\""
        )),
    }
}

/// The entry id `value` holds, when it is a whole number an app could have sent.
fn entry_id(value: &Argument) -> Result<MenuEntryId, String> {
    let Argument::Number(number) = value else {
        return Err("systray_menu takes a whole number as the entry id".into());
    };
    Some(f64_to_i64(*number))
        .filter(|whole| cranky_primitives::numeric::i64_to_f64(*whole).eq(number))
        .and_then(|whole| i32::try_from(whole).ok())
        .map(MenuEntryId::new)
        .ok_or_else(|| "systray_menu takes a whole number as the entry id".into())
}

/// What `sys.systray` queued and the actor has not taken yet; clones share it.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct MenuOutbox(Arc<Mutex<Option<MenuRequest>>>);

impl MenuOutbox {
    /// Queues closing the open menu.
    pub(in crate::adapters) fn close(&self) {
        *self.lock() = Some(MenuRequest::Close);
    }

    /// The queued request, leaving none.
    pub(in crate::adapters) fn take(&self) -> Option<MenuRequest> {
        self.lock().take()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<MenuRequest>> {
        // A poisoned lock still holds a whole value: it is only ever replaced.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_each_verb_builds_its_request() {
        let id = [Argument::Number(7.0)];
        let seven = MenuEntryId::new(7);
        assert_eq!(
            menu_request("activate", &id),
            Ok(MenuRequest::Activate(seven))
        );
        assert_eq!(menu_request("open", &id), Ok(MenuRequest::Open(seven)));
        assert_eq!(menu_request("close", &[]), Ok(MenuRequest::Close));
    }

    #[test]
    fn test_an_unknown_verb_or_a_bad_id_is_refused() {
        let bad = [
            ("toggle", vec![Argument::Number(1.0)]),
            ("activate", vec![]),
            ("activate", vec![Argument::Number(1.5)]),
            ("open", vec![Argument::Number(3e10)]),
            ("open", vec![Argument::Text("1".into())]),
            ("close", vec![Argument::Number(1.0)]),
        ];
        for (verb, arguments) in bad {
            assert!(
                menu_request(verb, &arguments).is_err(),
                "{verb} {arguments:?}"
            );
        }
    }

    #[test]
    fn test_the_outbox_hands_a_close_over_once() {
        let outbox = MenuOutbox::default();
        let queue = outbox.clone();
        queue.close();
        assert_eq!(outbox.take(), Some(MenuRequest::Close));
        assert_eq!(outbox.take(), None);
    }
}
