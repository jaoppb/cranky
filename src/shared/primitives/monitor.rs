use super::focus::MonitorFocus;
use super::geometry::{self, Size};
use super::ids::MonitorId;
use serde::{Deserialize, Serialize};

/// A special workspace as scripts see it: its number on older Hyprland, else its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ScriptWorkspaceId {
    /// A number, as an integer.
    Number(i32),
    /// A name such as `special:magic`, as a string.
    Name(String),
}

/// Information about a monitor/display output exposed to script environments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptMonitorInfo {
    id: MonitorId,
    name: String,
    size: Size,
    scale: geometry::Scale,
    #[serde(rename = "is_focused")]
    focus: MonitorFocus,
    active_workspace_id: Option<i32>,
    special_workspace_id: Option<ScriptWorkspaceId>,
}

impl ScriptMonitorInfo {
    #[must_use]
    pub(crate) fn with_name(mut self, name: String) -> Self {
        self.name = name;
        self
    }

    #[must_use]
    pub(crate) const fn with_size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    #[must_use]
    pub(crate) const fn with_scale(mut self, scale: geometry::Scale) -> Self {
        self.scale = scale;
        self
    }

    #[must_use]
    pub(crate) const fn with_focused(mut self, focus: MonitorFocus) -> Self {
        self.focus = focus;
        self
    }

    #[must_use]
    pub(crate) fn with_workspaces(
        mut self,
        active: Option<i32>,
        special: Option<ScriptWorkspaceId>,
    ) -> Self {
        self.active_workspace_id = active;
        self.special_workspace_id = special;
        self
    }

    #[must_use]
    pub(crate) fn from_id(id: &MonitorId) -> Self {
        let name = id.as_str().to_string();
        Self {
            id: id.clone(),
            name,
            size: Size::new(0, 0),
            scale: geometry::Scale::new(1.0),
            focus: MonitorFocus::Unfocused,
            active_workspace_id: None,
            special_workspace_id: None,
        }
    }

    #[must_use]
    pub(crate) const fn id(&self) -> &MonitorId {
        &self.id
    }

    #[must_use]
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The name scripts see, in Lua and Rhai alike: the monitor's name, or
    /// its id when it has none.
    #[must_use]
    pub(crate) fn display_name(&self) -> String {
        if self.name().is_empty() {
            self.id().as_str().to_string()
        } else {
            self.name().to_string()
        }
    }

    #[must_use]
    pub(crate) const fn size(&self) -> Size {
        self.size
    }

    #[must_use]
    pub(crate) const fn scale(&self) -> geometry::Scale {
        self.scale
    }

    #[must_use]
    pub(crate) const fn is_focused(&self) -> bool {
        self.focus.is_focused()
    }

    #[must_use]
    pub(crate) const fn active_workspace_id(&self) -> Option<i32> {
        self.active_workspace_id
    }

    #[must_use]
    pub(crate) const fn special_workspace_id(&self) -> Option<&ScriptWorkspaceId> {
        self.special_workspace_id.as_ref()
    }
}
