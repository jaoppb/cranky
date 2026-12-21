//! The state of a module as the stats name it.

/// Whether a module has a running task: `running`, `in_stage`, `unloaded` or `dead`, or the text
/// of a state a newer bar knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleState {
    /// At least one task of the module is alive.
    Running,
    /// A task of the module has been in one stage of its work for long enough to be worth a
    /// mention, which a frozen bar shows.
    InStage,
    /// The module has counters but no task, because the config dropped it.
    Unloaded,
    /// At least one copy of the module panicked since its last reload; wins over the others.
    Dead,
    /// A state this version does not know, as the bar spelled it.
    Other(String),
}

impl ModuleState {
    /// The state as the wire spells it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Running => "running",
            Self::InStage => "in_stage",
            Self::Unloaded => "unloaded",
            Self::Dead => "dead",
            Self::Other(text) => text,
        }
    }

    /// The state a wire `text` names.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        match text {
            "running" => Self::Running,
            "in_stage" => Self::InStage,
            "unloaded" => Self::Unloaded,
            "dead" => Self::Dead,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Whether the module has a live task, which is what sorts it first.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self, Self::Running | Self::InStage)
    }
}
