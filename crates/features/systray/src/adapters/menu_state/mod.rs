//! The open menu's entries and the chain of open submenus, and what a request does to them.
use cranky_events::state::systray::{Enablement, EntryKind, MenuEntry, MenuEntryId};

/// What choosing an entry asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Activation {
    /// Nothing: no such entry, or one that cannot be chosen.
    Ignored,
    /// Tell the app, and leave the menu open.
    Stays,
    /// Tell the app, and close the menu.
    Closes,
}

/// What opening a submenu did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Submenu {
    /// Nothing: no such entry, or one with no submenu to open.
    Ignored,
    /// Its submenu is now the innermost open one.
    Opened,
    /// It was the innermost open one, and is closed.
    Closed,
}

#[derive(Debug, Default)]
pub(super) struct OpenMenu {
    entries: Vec<MenuEntry>,
    open: Vec<MenuEntryId>,
}

/// The entry `id` of `level` or below, after the entries leading to it.
fn path_to(level: &[MenuEntry], id: MenuEntryId) -> Option<Vec<&MenuEntry>> {
    level.iter().find_map(|entry| {
        if entry.id() == id {
            return Some(vec![entry]);
        }
        let mut path = path_to(entry.children()?, id)?;
        path.insert(0, entry);
        Some(path)
    })
}

/// Whether `entry` reacts to being chosen or opened.
fn reacts(entry: &MenuEntry) -> bool {
    entry.enabled() == Enablement::Enabled && entry.kind() == EntryKind::Entry
}

impl OpenMenu {
    pub(super) fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    pub(super) fn open(&self) -> &[MenuEntryId] {
        &self.open
    }

    /// Takes a new reading of the menu, cutting the open chain at the first entry that is gone or
    /// lost its submenu.
    pub(super) fn replace(&mut self, entries: Vec<MenuEntry>) {
        self.entries = entries;
        let mut level = self.entries.as_slice();
        let still_there = self.open.iter().take_while(|id| {
            let found = level.iter().find(|entry| entry.id() == **id);
            let children = found.and_then(MenuEntry::children);
            level = children.unwrap_or_default();
            children.is_some()
        });
        let kept = still_there.count();
        self.open.truncate(kept);
    }

    fn entry(&self, id: MenuEntryId) -> Option<&MenuEntry> {
        path_to(&self.entries, id)?.pop()
    }

    pub(super) fn activate(&self, id: MenuEntryId) -> Activation {
        match self.entry(id) {
            Some(entry) if !reacts(entry) || entry.children().is_some() => Activation::Ignored,
            Some(entry) if entry.toggle().is_some() => Activation::Stays,
            Some(_) => Activation::Closes,
            None => Activation::Ignored,
        }
    }

    pub(super) fn open_submenu(&mut self, id: MenuEntryId) -> Submenu {
        if self.open.last() == Some(&id) {
            self.open.pop();
            return Submenu::Closed;
        }
        let Some(path) = path_to(&self.entries, id) else {
            return Submenu::Ignored;
        };
        let opens = |entry: &&MenuEntry| reacts(entry) && entry.children().is_some();
        if !path.last().is_some_and(opens) {
            return Submenu::Ignored;
        }
        self.open = path.iter().map(|entry| entry.id()).collect();
        Submenu::Opened
    }
}

#[cfg(test)]
mod tests;
