//! Settings of the root module, the bar itself: its script, height, alignment, margins and options.
use cranky_primitives::geometry::BarHeight;
use cranky_primitives::{ModuleName, ModuleOptions};

use super::margin::MarginConfig;
use super::types::VerticalAlignment;

/// Settings of the root module, the bar itself, from the `[root]` table.
#[derive(Debug, Clone, PartialEq)]
pub struct RootConfig {
    name: ModuleName,
    height: BarHeight,
    vertical_alignment: VerticalAlignment,
    margin: MarginConfig,
    options: ModuleOptions,
}

impl Default for RootConfig {
    fn default() -> Self {
        Self {
            name: ModuleName::new("bar"),
            height: BarHeight::new(30),
            vertical_alignment: VerticalAlignment::default(),
            margin: MarginConfig::default(),
            options: ModuleOptions::default(),
        }
    }
}

impl RootConfig {
    /// These settings with the bar's script name replaced; every `[root]` key is optional and
    /// defaults on its own, so each one is set on its own.
    #[must_use]
    pub(crate) fn with_name(mut self, name: ModuleName) -> Self {
        self.name = name;
        self
    }

    /// These settings with the bar height replaced.
    #[must_use]
    pub const fn with_height(mut self, height: BarHeight) -> Self {
        self.height = height;
        self
    }

    /// These settings with the vertical alignment replaced.
    #[must_use]
    pub(crate) const fn with_vertical_alignment(
        mut self,
        vertical_alignment: VerticalAlignment,
    ) -> Self {
        self.vertical_alignment = vertical_alignment;
        self
    }

    /// These settings with the margins replaced.
    #[must_use]
    pub const fn with_margin(mut self, margin: MarginConfig) -> Self {
        self.margin = margin;
        self
    }

    /// These settings with the remaining `[root]` keys replaced.
    #[must_use]
    pub fn with_options(mut self, options: ModuleOptions) -> Self {
        self.options = options;
        self
    }

    /// The module name of the root, `bar` by default.
    #[must_use]
    pub const fn name(&self) -> &ModuleName {
        &self.name
    }

    /// Height the bar's layer surface is sized to, in logical pixels.
    #[must_use]
    pub const fn height(&self) -> BarHeight {
        self.height
    }

    /// Margins applied to the bar's layer surface.
    #[must_use]
    pub const fn margin(&self) -> &MarginConfig {
        &self.margin
    }

    /// The remaining `[root]` keys: their `left`/`center`/`right` arrays pick the slot modules, and
    /// the whole table is handed to the bar script as its options when `[modules]` has no entry for
    /// the root.
    #[must_use]
    pub const fn options(&self) -> &ModuleOptions {
        &self.options
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl RootConfig {
        /// Vertical alignment set by `vertical_alignment` in `[root]`.
        #[must_use]
        pub const fn vertical_alignment(&self) -> VerticalAlignment {
            self.vertical_alignment
        }
    }
}
