//! The `com.canonical.dbusmenu` object an item publishes its menu on.
use std::collections::HashMap;
use zbus::{OwnedVariant, Proxy, Variant};

/// A `GetLayout` node: its id, its properties and its children, each a variant of a node.
pub(super) type RawNode = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);

/// The menu object of one item. Built on a plain [`Proxy`], as the generated kind would take more
/// arguments per method than a function here may.
#[derive(Debug, Clone)]
pub(super) struct DbusMenu(Proxy<'static>);

impl DbusMenu {
    pub(super) async fn new(
        conn: &zbus::Connection,
        (destination, path): (String, String),
    ) -> zbus::Result<Self> {
        let proxy = Proxy::new(conn, destination, path, "com.canonical.dbusmenu").await?;
        Ok(Self(proxy))
    }

    pub(super) const fn proxy(&self) -> &Proxy<'static> {
        &self.0
    }

    /// `AboutToShow`: whether the layout under `id` has to be read again.
    pub(super) async fn about_to_show(&self, id: i32) -> zbus::Result<bool> {
        self.0.call("AboutToShow", &(id,)).await
    }

    /// `GetLayout` of the whole menu, `depth` levels deep with every property.
    pub(super) async fn layout(&self, depth: i32) -> zbus::Result<RawNode> {
        let all: [&str; 0] = [];
        let (_revision, root): (u32, RawNode) =
            self.0.call("GetLayout", &(0_i32, depth, &all[..])).await?;
        Ok(root)
    }

    /// `Event` `clicked` on the entry `id`.
    pub(super) async fn clicked(&self, id: i32) -> zbus::Result<()> {
        let data = Variant::I32(0);
        self.0.call("Event", &(id, "clicked", &data, 0_u32)).await
    }
}
