//! Which open entry a notification is sent into.
use super::super::incoming::Incoming;
use super::entry::Entry;

/// What a notification does to the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Match {
    /// It takes the place of the entry with this id.
    Replace(u32),
    /// It counts the entry with this id once more.
    Repeat(u32),
    /// It is a new entry.
    New,
}

/// The entry of `entries`, oldest first, that `incoming` is sent into: the one it replaces by id,
/// else the one with its tag, else the newest one that says the same.
pub(super) fn find(entries: &[Entry], incoming: &Incoming) -> Match {
    let by_id = entries
        .iter()
        .find(|entry| entry.id() == incoming.replaces_id());
    let replaced = by_id.or_else(|| {
        entries
            .iter()
            .find(|entry| entry.content().shares_tag(incoming))
    });
    if let Some(entry) = replaced {
        return Match::Replace(entry.id());
    }
    entries
        .iter()
        .rev()
        .find(|entry| entry.content().repeats(incoming))
        .map_or(Match::New, |entry| Match::Repeat(entry.id()))
}
