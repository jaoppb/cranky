//! Where in its life a script failed: what `script_errors` is counted by.

/// The call that failed. Only the kind is counted; the error text is never kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptErrorKind {
    /// The script's `init` or `metadata`, so the module did not load.
    Init,
    /// The script's `refresh`.
    Refresh,
    /// The script's `render`: it threw, or returned a tree the runtime rejects.
    Render,
    /// A callback the script bound to an event, such as a click, a scroll or a slider move.
    Callback,
}

impl ScriptErrorKind {
    /// Every kind, in the fixed order of the declaration; a kind sits at its own index.
    pub const ALL: [Self; 4] = [Self::Init, Self::Refresh, Self::Render, Self::Callback];

    /// The name readers print: `init`, `refresh`, `render` or `callback`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Refresh => "refresh",
            Self::Render => "render",
            Self::Callback => "callback",
        }
    }

    /// The position of the kind in [`Self::ALL`].
    pub(super) const fn index(self) -> usize {
        match self {
            Self::Init => 0,
            Self::Refresh => 1,
            Self::Render => 2,
            Self::Callback => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_kind_sits_at_its_own_index() {
        for (index, kind) in ScriptErrorKind::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), index, "{}", kind.name());
        }
    }
}
