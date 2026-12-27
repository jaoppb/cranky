//! The names a module can still use that a later release stops reading.

/// A deprecated name a module uses, with the one that replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeprecatedName {
    /// The `bar` global.
    Global,
    /// `config.bars`.
    ConfigList,
    /// `signals.bars`.
    SignalTable,
    /// The `bars` subscription of `metadata()`.
    Subscription,
    /// `sys.bar`.
    SysCommand,
    /// `ui.action.bar`.
    Action,
    /// The `bar` option of `drawer_toggle`.
    DrawerOption,
}

impl DeprecatedName {
    /// The name as the module writes it today.
    #[must_use]
    pub const fn old(self) -> &'static str {
        match self {
            Self::Global => "bar",
            Self::ConfigList => "config.bars",
            Self::SignalTable => "signals.bars",
            Self::Subscription => "subscriptions = \"bars\"",
            Self::SysCommand => "sys.bar",
            Self::Action => "ui.action.bar",
            Self::DrawerOption => "options.bar",
        }
    }

    /// The name to write instead.
    #[must_use]
    pub const fn new_name(self) -> &'static str {
        match self {
            Self::Global => "surface",
            Self::ConfigList => "config.surfaces",
            Self::SignalTable => "signals.surfaces",
            Self::Subscription => "subscriptions = \"surfaces\"",
            Self::SysCommand => "sys.surface",
            Self::Action => "ui.action.surface",
            Self::DrawerOption => "options.surface",
        }
    }

    /// One sentence saying that a module uses `names`, which must not be empty, and what to write
    /// instead; the same words for the log and for `config check`.
    #[must_use]
    pub fn sentence(names: &[Self]) -> String {
        let listed = |word: fn(Self) -> &'static str| {
            names
                .iter()
                .map(|name| format!("`{}`", word(*name)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "uses {}, deprecated and gone in v0.26.0: use {}",
            listed(Self::old),
            listed(Self::new_name)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_sentence_lists_each_old_name_and_its_replacement_in_order() {
        let sentence = DeprecatedName::sentence(&[DeprecatedName::Global, DeprecatedName::Action]);

        assert_eq!(
            sentence,
            "uses `bar`, `ui.action.bar`, deprecated and gone in v0.26.0: \
             use `surface`, `ui.action.surface`"
        );
    }
}
