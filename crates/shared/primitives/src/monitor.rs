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
    size: Option<Size>,
    scale: geometry::Scale,
    #[serde(rename = "is_focused")]
    focus: MonitorFocus,
    active_workspace_id: Option<i32>,
    special_workspace_id: Option<ScriptWorkspaceId>,
}

impl ScriptMonitorInfo {
    /// This info with its name replaced.
    #[must_use]
    pub fn with_name(mut self, name: String) -> Self {
        self.name = name;
        self
    }

    /// This info with its size replaced.
    #[must_use]
    pub const fn with_size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }

    /// This info with its scale replaced.
    #[must_use]
    pub const fn with_scale(mut self, scale: geometry::Scale) -> Self {
        self.scale = scale;
        self
    }

    /// This info with its focus replaced.
    #[must_use]
    pub const fn with_focused(mut self, focus: MonitorFocus) -> Self {
        self.focus = focus;
        self
    }

    /// This info with its active and special workspaces replaced.
    #[must_use]
    pub fn with_workspaces(
        mut self,
        active: Option<i32>,
        special: Option<ScriptWorkspaceId>,
    ) -> Self {
        self.active_workspace_id = active;
        self.special_workspace_id = special;
        self
    }

    /// Info for the monitor `id` that knows nothing else: no size, scale 1, unfocused, no workspaces.
    #[must_use]
    pub fn from_id(id: &MonitorId) -> Self {
        let name = id.as_str().to_string();
        Self {
            id: id.clone(),
            name,
            size: None,
            scale: geometry::Scale::new(1.0),
            focus: MonitorFocus::Unfocused,
            active_workspace_id: None,
            special_workspace_id: None,
        }
    }

    /// The id the compositor knows the monitor by.
    #[must_use]
    pub const fn id(&self) -> &MonitorId {
        &self.id
    }

    /// The monitor's name, empty when it has none.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name scripts see, in Lua and Rhai alike: the monitor's name, or
    /// its id when it has none.
    #[must_use]
    pub fn display_name(&self) -> String {
        if self.name().is_empty() {
            self.id().as_str().to_string()
        } else {
            self.name().to_string()
        }
    }

    /// The monitor's size in logical pixels, or `None` until the compositor has told it.
    #[must_use]
    pub const fn size(&self) -> Option<Size> {
        self.size
    }

    /// The monitor's output scale.
    #[must_use]
    pub const fn scale(&self) -> geometry::Scale {
        self.scale
    }

    /// Whether the monitor has the pointer or keyboard focus.
    #[must_use]
    pub const fn is_focused(&self) -> bool {
        self.focus.is_focused()
    }

    /// The workspace the monitor shows, when it is known.
    #[must_use]
    pub const fn active_workspace_id(&self) -> Option<i32> {
        self.active_workspace_id
    }

    /// The special workspace the monitor shows, or `None` when it shows none.
    #[must_use]
    pub const fn special_workspace_id(&self) -> Option<&ScriptWorkspaceId> {
        self.special_workspace_id.as_ref()
    }
}
