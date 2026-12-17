//! What both engines share of `sys.mpris`: the verbs that carry a number, and the queue of
//! controls and the position watch a script leaves for its module to hand on.
use cranky_events::signals::PositionWatch;
use cranky_events::state::mpris::{MprisCommand, MprisControl, MprisNumber, PlayerName};
use std::sync::{Arc, Mutex};

/// A verb's name and the command it builds from its number.
pub(in crate::adapters) type ValueVerb = (&'static str, fn(MprisNumber) -> MprisCommand);

/// The `ui.action.mpris` and `sys.mpris` verbs that take a number after the player, and the
/// command each one sends.
pub(in crate::adapters) const VALUE_VERBS: [ValueVerb; 4] = [
    ("seek", MprisCommand::Seek),
    ("set_position", MprisCommand::SetPosition),
    ("set_volume", MprisCommand::SetVolume),
    ("step_volume", MprisCommand::StepVolume),
];

/// What a script left that its module has not taken yet.
#[derive(Debug, Default)]
struct Pending {
    controls: Vec<MprisControl>,
    watch: Option<PositionWatch>,
}

/// The controls a script queued with `sys.mpris` and the latest `sys.mpris.watch_position` call,
/// which its module has not taken yet.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct MprisOutbox {
    pending: Arc<Mutex<Pending>>,
}

impl MprisOutbox {
    /// Queues `command` for `player`, untouched: the app validates it.
    pub(in crate::adapters) fn push(&self, player: String, command: MprisCommand) {
        let control = MprisControl::new(PlayerName::new(player), command);
        self.locked().controls.push(control);
    }

    /// Records that the script wants the positions polled, or stops; a later call replaces an
    /// earlier one that was not taken.
    pub(in crate::adapters) fn watch(&self, watching: PositionWatch) {
        self.locked().watch = Some(watching);
    }

    /// Hands over the queued controls in order, leaving none.
    pub(in crate::adapters) fn take_controls(&self) -> Vec<MprisControl> {
        std::mem::take(&mut self.locked().controls)
    }

    /// Hands over the latest watch call, leaving none.
    pub(in crate::adapters) fn take_watch(&self) -> Option<PositionWatch> {
        self.locked().watch.take()
    }

    /// The pending state, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_controls_keep_their_order_and_are_taken_once() {
        let outbox = MprisOutbox::default();
        let seek = MprisCommand::Seek(MprisNumber::new(5.0));
        outbox.push("a".to_string(), seek);
        outbox.push("b".to_string(), MprisCommand::Next);
        let taken = outbox.take_controls();
        let expected = [
            MprisControl::new(PlayerName::new("a"), seek),
            MprisControl::new(PlayerName::new("b"), MprisCommand::Next),
        ];
        assert_eq!(taken, expected);
        assert_eq!(outbox.take_controls().len(), 0);
    }

    #[test]
    fn test_the_latest_watch_wins_and_is_taken_once() {
        let outbox = MprisOutbox::default();
        assert_eq!(outbox.take_watch(), None);
        outbox.watch(PositionWatch::Start);
        outbox.watch(PositionWatch::Stop);
        assert_eq!(outbox.take_watch(), Some(PositionWatch::Stop));
        assert_eq!(outbox.take_watch(), None);
    }
}
