//! Reads a `GetLayout` reply into entries, within the bounds a menu may not pass.
use cranky_events::state::systray::{
    CheckState, Enablement, EntryKind, MenuEntry, MenuEntryId, Toggle,
};
use std::collections::{BTreeSet, HashMap};
use zbus::{OwnedVariant, Variant};

/// Levels of a menu, the root's entries being the first; also the depth asked of the app.
pub(super) const MAX_DEPTH: u8 = 8;
/// Entries of one level.
const MAX_PER_LEVEL: usize = 256;
/// Entries of a whole menu.
const MAX_ENTRIES: usize = 2048;
/// Characters of a label.
const MAX_LABEL: usize = 256;
/// Bytes of an entry's `icon-data`.
const MAX_ICON_BYTES: usize = 1024 * 1024;

/// A bound a reply passed, each logged once per read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Excess {
    Depth,
    Level,
    Entries,
    Label,
    Icon,
}

impl Excess {
    const fn dropped(self) -> &'static str {
        match self {
            Self::Depth => "levels below the 8th",
            Self::Level => "entries after the 256th of a level",
            Self::Entries => "entries after the 2048th",
            Self::Label => "label characters after the 256th",
            Self::Icon => "icon data over 1 MiB",
        }
    }
}

/// Where an entry's picture can come from.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct IconSource {
    pub(super) data: Option<Vec<u8>>,
    pub(super) name: Option<String>,
}

/// An entry as read, whose picture and submenu are not yet part of it.
#[derive(Debug)]
pub(super) struct ParsedEntry {
    pub(super) entry: MenuEntry,
    pub(super) icon: IconSource,
    pub(super) children: Option<Vec<Self>>,
}

/// The properties of one node, by name.
type Props<'value> = HashMap<&'value str, &'value Variant<'value>>;

/// A node taken apart.
struct Node<'value> {
    id: i32,
    props: Props<'value>,
    children: Vec<&'value Variant<'value>>,
}

/// `value` without the variants around it.
fn unwrapped<'value>(value: &'value Variant<'value>) -> &'value Variant<'value> {
    match value {
        Variant::Variant(inner) => unwrapped(inner),
        other => other,
    }
}

impl<'value> Node<'value> {
    /// The node `value` holds, `None` for anything else.
    fn read(value: &'value Variant<'value>) -> Option<Self> {
        let Variant::Structure(structure) = unwrapped(value) else {
            return None;
        };
        let [
            Variant::I32(id),
            Variant::Dict(dict),
            Variant::Array(children),
        ] = structure.fields()
        else {
            return None;
        };
        let props = dict.iter().filter_map(|(key, held)| match key {
            Variant::Str(name) => Some((name.as_str(), unwrapped(held))),
            _ => None,
        });
        Some(Self {
            id: *id,
            props: props.collect(),
            children: children.iter().collect(),
        })
    }

    fn text(&self, name: &str) -> Option<&'value str> {
        match self.props.get(name).copied() {
            Some(Variant::Str(text)) => Some(text.as_str()),
            _ => None,
        }
    }

    fn flag(&self, name: &str) -> Option<bool> {
        match self.props.get(name).copied() {
            Some(Variant::Bool(flag)) => Some(*flag),
            _ => None,
        }
    }

    fn toggle(&self) -> Option<Toggle> {
        match self.text("toggle-type")? {
            "checkmark" => Some(Toggle::Check),
            "radio" => Some(Toggle::Radio),
            _ => None,
        }
    }

    fn checked(&self) -> CheckState {
        let state = self.props.get("toggle-state").copied();
        CheckState::from(matches!(state, Some(Variant::I32(1))))
    }

    fn kind(&self) -> EntryKind {
        if self.text("type") == Some("separator") {
            EntryKind::Separator
        } else {
            EntryKind::Entry
        }
    }

    fn opens_submenu(&self) -> bool {
        self.text("children-display") == Some("submenu") || !self.children.is_empty()
    }
}

/// `raw` without its access key marks: a single `_` goes and `__` stands for `_`.
fn without_access_keys(raw: &str) -> String {
    let mut label = String::with_capacity(raw.len());
    let mut characters = raw.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '_' {
            label.push(character);
        } else if characters.next_if_eq(&'_').is_some() {
            label.push('_');
        }
    }
    label
}

/// What a read has kept and dropped so far.
#[derive(Default)]
struct Reading {
    entries: usize,
    excess: BTreeSet<Excess>,
}

impl Reading {
    fn level(&mut self, children: &[&Variant<'_>], depth: u8) -> Vec<ParsedEntry> {
        let visible = children
            .iter()
            .filter_map(|&child| Node::read(child))
            .filter(|node| node.flag("visible") != Some(false));
        visible
            .enumerate()
            .map_while(|(held, node)| self.fitting(&node, (held, depth)))
            .collect()
    }

    /// The entry of `node`, `None` when a level already holding `held` cannot take it.
    fn fitting(&mut self, node: &Node<'_>, (held, depth): (usize, u8)) -> Option<ParsedEntry> {
        self.has_room(held).then(|| self.entry(node, depth))
    }

    /// Whether one more entry fits a level already holding `held`; counts it when it does.
    fn has_room(&mut self, held: usize) -> bool {
        if held >= MAX_PER_LEVEL {
            self.excess.insert(Excess::Level);
        } else if self.entries >= MAX_ENTRIES {
            self.excess.insert(Excess::Entries);
        } else {
            self.entries = self.entries.saturating_add(1);
            return true;
        }
        false
    }

    fn entry(&mut self, node: &Node<'_>, depth: u8) -> ParsedEntry {
        let label = self.label(node.text("label").unwrap_or_default());
        let entry = MenuEntry::new(MenuEntryId::new(node.id), label)
            .with_kind(node.kind())
            .with_enabled(Enablement::from(node.flag("enabled") != Some(false)))
            .with_toggle(node.toggle(), node.checked());
        let icon = IconSource {
            data: self.icon_data(node),
            name: node.text("icon-name").map(str::to_owned),
        };
        let children = node.opens_submenu().then(|| self.submenu(node, depth));
        ParsedEntry {
            entry,
            icon,
            children,
        }
    }

    fn submenu(&mut self, node: &Node<'_>, depth: u8) -> Vec<ParsedEntry> {
        if depth < MAX_DEPTH {
            return self.level(&node.children, depth.saturating_add(1));
        }
        if !node.children.is_empty() {
            self.excess.insert(Excess::Depth);
        }
        Vec::new()
    }

    fn label(&mut self, raw: &str) -> String {
        let mut label = without_access_keys(raw);
        if let Some((end, _)) = label.char_indices().nth(MAX_LABEL) {
            label.truncate(end);
            self.excess.insert(Excess::Label);
        }
        label
    }

    fn icon_data(&mut self, node: &Node<'_>) -> Option<Vec<u8>> {
        let Some(Variant::Array(array)) = node.props.get("icon-data").copied() else {
            return None;
        };
        if array.len() > MAX_ICON_BYTES {
            self.excess.insert(Excess::Icon);
            return None;
        }
        let bytes = array.iter().map(|byte| match byte {
            Variant::U8(byte) => Some(*byte),
            _ => None,
        });
        bytes.collect()
    }
}

/// The root level of the menu whose root node has the children `children`, everything past a
/// bound dropped and logged.
pub(super) fn parse_layout(children: &[OwnedVariant]) -> Vec<ParsedEntry> {
    let children: Vec<&Variant<'_>> = children.iter().map(|child| &**child).collect();
    let mut reading = Reading::default();
    let level = reading.level(&children, 1);
    reading.excess.into_iter().for_each(log_excess);
    level
}

/// Logs one bound a menu passed, out of line to keep its caller under `cognitive_complexity`.
fn log_excess(excess: Excess) {
    tracing::warn!("Tray menu cut: dropped {}", excess.dropped());
}

#[cfg(test)]
mod tests;
