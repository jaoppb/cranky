//! The menu a tray item publishes over `com.canonical.dbusmenu`, as scripts see it, and what a
//! script may ask of the open one.
use super::icon::IconImage;
use super::identifiers::SystrayId;
use cranky_primitives::MonitorId;
use serde::{Deserialize, Serialize};

/// The number an app gives an entry of its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MenuEntryId(i32);

impl MenuEntryId {
    /// Wraps the id as the app sent it.
    #[must_use]
    pub const fn new(id: i32) -> Self {
        Self(id)
    }

    /// The id as the app sent it.
    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }
}

/// Whether an entry is something to choose or a line between groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    /// Something with a label.
    #[default]
    Entry,
    /// A gap between groups of entries.
    Separator,
}

/// The mark an entry can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Toggle {
    /// A check mark, one of several that may be on.
    Check,
    /// A radio mark, one of a group.
    Radio,
}

/// Whether an entry can be chosen; scripts read it as a boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "bool", into = "bool")]
pub enum Enablement {
    /// It can be chosen.
    #[default]
    Enabled,
    /// It is shown but cannot be chosen.
    Disabled,
}

impl From<bool> for Enablement {
    fn from(enabled: bool) -> Self {
        if enabled {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }
}

impl From<Enablement> for bool {
    fn from(enablement: Enablement) -> Self {
        matches!(enablement, Enablement::Enabled)
    }
}

/// Whether the mark of a check or radio entry is on; scripts read it as a boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "bool", into = "bool")]
pub enum CheckState {
    /// The mark is on.
    Checked,
    /// The mark is off, or the entry has none.
    #[default]
    Unchecked,
}

impl From<bool> for CheckState {
    fn from(checked: bool) -> Self {
        if checked {
            Self::Checked
        } else {
            Self::Unchecked
        }
    }
}

impl From<CheckState> for bool {
    fn from(state: CheckState) -> Self {
        matches!(state, CheckState::Checked)
    }
}

/// One entry of a menu; a new one is an enabled, unmarked, plain entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MenuEntry {
    id: MenuEntryId,
    kind: EntryKind,
    label: String,
    enabled: Enablement,
    toggle: Option<Toggle>,
    checked: CheckState,
    icon: Option<IconImage>,
    children: Option<Vec<Self>>,
}

impl MenuEntry {
    /// The entry the app numbers `id`, labelled `label`.
    #[must_use]
    pub fn new(id: MenuEntryId, label: impl Into<String>) -> Self {
        Self {
            id,
            kind: EntryKind::default(),
            label: label.into(),
            enabled: Enablement::default(),
            toggle: None,
            checked: CheckState::default(),
            icon: None,
            children: None,
        }
    }

    /// This entry of the kind `kind`.
    #[must_use]
    pub const fn with_kind(mut self, kind: EntryKind) -> Self {
        self.kind = kind;
        self
    }

    /// This entry, choosable or not.
    #[must_use]
    pub const fn with_enabled(mut self, enabled: Enablement) -> Self {
        self.enabled = enabled;
        self
    }

    /// This entry showing the mark `toggle` in the state `checked`.
    #[must_use]
    pub const fn with_toggle(mut self, toggle: Option<Toggle>, checked: CheckState) -> Self {
        self.toggle = toggle;
        self.checked = checked;
        self
    }

    /// This entry with the picture `icon`.
    #[must_use]
    pub fn with_icon(mut self, icon: Option<IconImage>) -> Self {
        self.icon = icon;
        self
    }

    /// This entry opening the submenu `children`; `None` for a plain entry.
    #[must_use]
    pub fn with_children(mut self, children: Option<Vec<Self>>) -> Self {
        self.children = children;
        self
    }

    /// The app's number for the entry.
    #[must_use]
    pub const fn id(&self) -> MenuEntryId {
        self.id
    }

    /// Whether it is an entry or a separator.
    #[must_use]
    pub const fn kind(&self) -> EntryKind {
        self.kind
    }

    /// The text, without access key marks.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether it can be chosen.
    #[must_use]
    pub const fn enabled(&self) -> Enablement {
        self.enabled
    }

    /// The mark it can show, if any.
    #[must_use]
    pub const fn toggle(&self) -> Option<Toggle> {
        self.toggle
    }

    /// Whether the mark is on.
    #[must_use]
    pub const fn checked(&self) -> CheckState {
        self.checked
    }

    /// The picture beside the label, if any.
    #[must_use]
    pub const fn icon(&self) -> Option<&IconImage> {
        self.icon.as_ref()
    }

    /// The entries of the submenu it opens, `None` for a plain entry.
    #[must_use]
    pub fn children(&self) -> Option<&[Self]> {
        self.children.as_deref()
    }
}

/// The open menu, as `signals.systray_menu` publishes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystrayMenu {
    item: SystrayId,
    monitor: MonitorId,
    entries: Vec<MenuEntry>,
    open: Vec<MenuEntryId>,
}

impl SystrayMenu {
    /// The menu of `item` opened on `monitor`, with its root `entries` and the chain of `open`
    /// submenus, outermost first.
    #[must_use]
    pub fn new(
        (item, monitor): (SystrayId, MonitorId),
        entries: Vec<MenuEntry>,
        open: Vec<MenuEntryId>,
    ) -> Self {
        Self {
            item,
            monitor,
            entries,
            open,
        }
    }

    /// The tray item the menu belongs to.
    #[must_use]
    pub const fn item(&self) -> &SystrayId {
        &self.item
    }

    /// The output the menu was opened on.
    #[must_use]
    pub const fn monitor(&self) -> &MonitorId {
        &self.monitor
    }

    /// The root level.
    #[must_use]
    pub fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    /// The open submenus, outermost first.
    #[must_use]
    pub fn open(&self) -> &[MenuEntryId] {
        &self.open
    }
}

/// What a script asks of the open menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MenuRequest {
    /// Choose an entry.
    Activate(MenuEntryId),
    /// Open the submenu of an entry, or close it when it is the innermost open one.
    Open(MenuEntryId),
    /// Close the whole menu.
    Close,
}
