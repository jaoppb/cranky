//! Settings of the root module, the bar itself: its script, height, alignment, margins and options,
//! and the `[root.unfocused]` overrides that apply on monitors Hyprland does not report as focused.
use cranky_primitives::geometry::BarHeight;
use cranky_primitives::{ModuleName, ModuleOptions};

use super::margin::{MarginConfig, PartialMarginConfig};
use super::types::VerticalAlignment;

/// Settings of the root module, the bar itself, from the `[root]` table.
/// `[root.unfocused]` overrides height and margin on unfocused monitors (its alignment is parsed
/// but unused).
#[derive(Debug, Clone, PartialEq)]
pub struct RootConfig {
    name: ModuleName,
    height: BarHeight,
    vertical_alignment: VerticalAlignment,
    margin: MarginConfig,
    unfocused: Option<PartialRootConfig>,
    options: ModuleOptions,
}

impl Default for RootConfig {
    fn default() -> Self {
        Self {
            name: ModuleName::new("bar"),
            height: BarHeight::new(30),
            vertical_alignment: VerticalAlignment::default(),
            margin: MarginConfig::default(),
            unfocused: None,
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
    pub(crate) const fn with_margin(mut self, margin: MarginConfig) -> Self {
        self.margin = margin;
        self
    }

    /// These settings with the `[root.unfocused]` overrides replaced.
    #[must_use]
    pub const fn with_unfocused(mut self, unfocused: Option<PartialRootConfig>) -> Self {
        self.unfocused = unfocused;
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

    /// Vertical alignment set by `vertical_alignment` in `[root]`.
    #[cfg(test)]
    #[must_use]
    pub const fn vertical_alignment(&self) -> VerticalAlignment {
        self.vertical_alignment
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

    /// This root with the `[root.unfocused]` overrides applied, as shown on a monitor without focus.
    #[must_use]
    pub fn as_unfocused(&self) -> Self {
        let mut base = self.clone();
        let Some(unfocused) = &self.unfocused else {
            return base;
        };
        if let Some(height) = unfocused.height() {
            base.height = height;
        }
        if let Some(vertical_alignment) = unfocused.vertical_alignment() {
            base.vertical_alignment = vertical_alignment;
        }
        if let Some(margin) = unfocused.margin() {
            base.margin = base.margin.with_partial_overrides(margin);
        }
        base
    }
}

/// The root settings an `[root.unfocused]` table overrides, each `None` when it leaves it alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartialRootConfig {
    height: Option<BarHeight>,
    vertical_alignment: Option<VerticalAlignment>,
    margin: Option<PartialMarginConfig>,
}

#[derive(Debug)]
/// The settings a `PartialRootConfig` is built from.
pub struct CreatePartialRootConfigCommand {
    height: Option<BarHeight>,
    vertical_alignment: Option<VerticalAlignment>,
    margin: Option<PartialMarginConfig>,
}

impl CreatePartialRootConfigCommand {
    /// Gathers the overrides of the bar's height, vertical alignment and margin.
    #[must_use]
    pub const fn new(
        height: Option<BarHeight>,
        vertical_alignment: Option<VerticalAlignment>,
        margin: Option<PartialMarginConfig>,
    ) -> Self {
        Self {
            height,
            vertical_alignment,
            margin,
        }
    }
}

impl PartialRootConfig {
    /// Builds the overrides from `cmd`.
    #[must_use]
    pub const fn new(cmd: CreatePartialRootConfigCommand) -> Self {
        Self {
            height: cmd.height,
            vertical_alignment: cmd.vertical_alignment,
            margin: cmd.margin,
        }
    }

    /// The overriding height, if any.
    #[must_use]
    pub const fn height(&self) -> Option<BarHeight> {
        self.height
    }
    /// The overriding vertical alignment, if any.
    #[must_use]
    pub const fn vertical_alignment(&self) -> Option<VerticalAlignment> {
        self.vertical_alignment
    }
    /// The overriding margin, if any.
    #[must_use]
    pub const fn margin(&self) -> Option<&PartialMarginConfig> {
        self.margin.as_ref()
    }
}
