//! Builders that gather every property of a tray item before a [`super::SystrayItem`] is made, and
//! the action an item is asked to perform, with the pointer position it was triggered at.
use super::enums::{SystrayActionName, SystrayCategory, SystrayStatus};
use super::icon::{SystrayIcon, SystrayTooltip};
use super::identifiers::{
    Destination, ItemId, ItemIsMenu, ObjectPath, SystrayAddress, SystrayId, Title, WindowId,
};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Position;

#[derive(Debug)]
/// Every property of a tray item, gathered before it is built.
pub struct CreateSystrayItemCommand {
    pub(crate) id: SystrayId,
    pub(crate) destination: Destination,
    pub(crate) path: ObjectPath,
    pub(crate) title: Title,
    pub(crate) status: SystrayStatus,
    pub(crate) icon: Option<SystrayIcon>,
    pub(crate) menu_path: Option<ObjectPath>,
    pub(crate) item_id: Option<ItemId>,
    pub(crate) category: SystrayCategory,
    pub(crate) window_id: Option<WindowId>,
    pub(crate) item_is_menu: ItemIsMenu,
    pub(crate) attention_icon: Option<SystrayIcon>,
    pub(crate) overlay_icon: Option<SystrayIcon>,
    pub(crate) tooltip: Option<SystrayTooltip>,
}

#[derive(Debug)]
/// The properties every tray item has, before the optional ones are added.
pub struct SystrayItemParams {
    id: SystrayId,
    address: SystrayAddress,
    title: Title,
    status: SystrayStatus,
    icon: Option<SystrayIcon>,
    menu_path: Option<ObjectPath>,
    category: SystrayCategory,
    item_is_menu: ItemIsMenu,
}

impl SystrayItemParams {
    /// Gathers the id, address and title of an item with its status, icon, menu, category and menu-only flag.
    #[must_use]
    pub const fn new(id: SystrayId, address: SystrayAddress, title: Title) -> Self {
        Self {
            id,
            address,
            title,
            status: SystrayStatus::Passive,
            icon: None,
            menu_path: None,
            category: SystrayCategory::ApplicationStatus,
            item_is_menu: ItemIsMenu::Activatable,
        }
    }

    /// These params with another status.
    #[must_use]
    pub const fn with_status(mut self, status: SystrayStatus) -> Self {
        self.status = status;
        self
    }

    /// These params with another icon.
    #[must_use]
    pub fn with_icon(mut self, icon: Option<SystrayIcon>) -> Self {
        self.icon = icon;
        self
    }

    /// These params with another menu path.
    #[must_use]
    pub fn with_menu_path(mut self, menu_path: Option<ObjectPath>) -> Self {
        self.menu_path = menu_path;
        self
    }

    /// These params with another category.
    #[must_use]
    pub fn with_category(mut self, category: SystrayCategory) -> Self {
        self.category = category;
        self
    }

    /// These params with another menu-only flag.
    #[must_use]
    pub const fn with_item_is_menu(mut self, item_is_menu: ItemIsMenu) -> Self {
        self.item_is_menu = item_is_menu;
        self
    }

    #[must_use]
    pub(crate) fn into_parts(
        self,
    ) -> (
        SystrayId,
        SystrayAddress,
        Title,
        SystrayStatus,
        Option<SystrayIcon>,
        Option<ObjectPath>,
        SystrayCategory,
        ItemIsMenu,
    ) {
        (
            self.id,
            self.address,
            self.title,
            self.status,
            self.icon,
            self.menu_path,
            self.category,
            self.item_is_menu,
        )
    }
}

impl CreateSystrayItemCommand {
    /// Builds the command from the properties every item has.
    #[must_use]
    pub fn new(params: SystrayItemParams) -> Self {
        let (id, address, title, status, icon, menu_path, category, item_is_menu) =
            params.into_parts();
        let (destination, path) = address.into_parts();
        Self {
            id,
            destination,
            path,
            title,
            status,
            icon,
            menu_path,
            item_id: None,
            category,
            window_id: None,
            item_is_menu,
            attention_icon: None,
            overlay_icon: None,
            tooltip: None,
        }
    }

    /// This command with the item's own id.
    #[must_use]
    pub fn with_item_id(mut self, item_id: Option<ItemId>) -> Self {
        self.item_id = item_id;
        self
    }

    /// This command with the window id the item reported.
    #[must_use]
    pub const fn with_window_id(mut self, window_id: Option<WindowId>) -> Self {
        self.window_id = window_id;
        self
    }

    /// This command with the icon shown when the item needs attention.
    #[must_use]
    pub fn with_attention_icon(mut self, attention_icon: Option<SystrayIcon>) -> Self {
        self.attention_icon = attention_icon;
        self
    }

    /// This command with the overlay icon.
    #[must_use]
    pub fn with_overlay_icon(mut self, overlay_icon: Option<SystrayIcon>) -> Self {
        self.overlay_icon = overlay_icon;
        self
    }

    /// This command with the tooltip.
    #[must_use]
    pub fn with_tooltip(mut self, tooltip: Option<SystrayTooltip>) -> Self {
        self.tooltip = tooltip;
        self
    }
}

/// One call of an SNI action on a tray item: which action, and the pointer position its D-Bus
/// method receives, or none when the trigger had no position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystrayActionCall {
    name: SystrayActionName,
    position: Option<Position>,
    monitor: Option<MonitorId>,
}

impl SystrayActionCall {
    /// `name` triggered at `position`, when the trigger had one.
    #[must_use]
    pub const fn new(name: SystrayActionName, position: Option<Position>) -> Self {
        Self {
            name,
            position,
            monitor: None,
        }
    }

    /// The action's name.
    #[must_use]
    pub const fn name(&self) -> &SystrayActionName {
        &self.name
    }

    /// The pointer position the action's D-Bus method receives; `None` is sent as (0, 0).
    #[must_use]
    pub const fn position(&self) -> Option<Position> {
        self.position
    }

    /// This call made from a click on the output `monitor`, which `"Menu"` opens on.
    #[must_use]
    pub fn on_monitor(mut self, monitor: MonitorId) -> Self {
        self.monitor = Some(monitor);
        self
    }

    /// The output of the click, when the action came from one.
    #[must_use]
    pub const fn monitor(&self) -> Option<&MonitorId> {
        self.monitor.as_ref()
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl CreateSystrayItemCommand {
        #[must_use]
        pub(crate) const fn id(&self) -> &SystrayId {
            &self.id
        }

        #[must_use]
        pub(crate) const fn destination(&self) -> &Destination {
            &self.destination
        }

        #[must_use]
        pub(crate) const fn path(&self) -> &ObjectPath {
            &self.path
        }

        #[must_use]
        pub(crate) const fn status(&self) -> &SystrayStatus {
            &self.status
        }

        #[must_use]
        pub(crate) const fn icon(&self) -> Option<&SystrayIcon> {
            self.icon.as_ref()
        }

        #[must_use]
        pub(crate) const fn menu_path(&self) -> Option<&ObjectPath> {
            self.menu_path.as_ref()
        }

        #[must_use]
        pub(crate) const fn item_id(&self) -> Option<&ItemId> {
            self.item_id.as_ref()
        }

        #[must_use]
        pub(crate) const fn category(&self) -> &SystrayCategory {
            &self.category
        }

        #[must_use]
        pub(crate) const fn window_id(&self) -> Option<WindowId> {
            self.window_id
        }

        #[must_use]
        pub(crate) const fn item_is_menu(&self) -> ItemIsMenu {
            self.item_is_menu
        }

        #[must_use]
        pub(crate) const fn attention_icon(&self) -> Option<&SystrayIcon> {
            self.attention_icon.as_ref()
        }

        #[must_use]
        pub(crate) const fn overlay_icon(&self) -> Option<&SystrayIcon> {
            self.overlay_icon.as_ref()
        }

        #[must_use]
        pub(crate) const fn tooltip(&self) -> Option<&SystrayTooltip> {
            self.tooltip.as_ref()
        }
    }
}
