//! Newtypes for the numbers and names Hyprland uses to identify workspaces and monitors.
use serde::Serialize;

/// What identifies a workspace: Hyprland's number, or the name of a special workspace, which
/// Hyprland 0.57 reports without any number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Hash)]
#[serde(untagged)]
pub(crate) enum WorkspaceId {
    /// A workspace with a number; special workspaces of older Hyprland have a negative one.
    Number(i32),
    /// A special workspace with no number, keyed by its name (`special:magic`).
    Special(String),
}

impl WorkspaceId {
    #[must_use]
    pub(crate) const fn new(id: i32) -> Self {
        Self::Number(id)
    }

    #[must_use]
    pub(crate) fn special(name: impl Into<String>) -> Self {
        Self::Special(name.into())
    }
}

impl std::fmt::Display for WorkspaceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(number) => write!(f, "{number}"),
            Self::Special(name) => write!(f, "{name}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Hash)]
pub(crate) struct MonitorName(String);

impl MonitorName {
    #[must_use]
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    #[must_use]
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for MonitorName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Hash)]
pub(crate) struct WorkspaceName(String);

impl WorkspaceName {
    #[must_use]
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for WorkspaceName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
