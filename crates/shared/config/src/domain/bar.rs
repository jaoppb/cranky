//! One named bar: the settings of a `[bar.<name>]` table.
use std::collections::BTreeMap;

use cranky_primitives::geometry::BarHeight;
use cranky_primitives::{ModuleName, ModuleOptions};

use super::bar_rule::BarRule;
use super::bar_types::{
    BarAlign, BarLayer, BarLength, BarName, BarSize, DismissTrigger, Edge, Exclusivity,
    KeyboardMode, MonitorPatterns, Visibility,
};
use super::margin::MarginConfig;
use super::root::RootConfig;
use super::style::PopupOverride;

/// A persistent bar or a drawer: one entity, told apart only by its values.
///
/// Until the issues that give each key its behaviour land, only `module`, `size`, `margin` and
/// the options reach the running bar's root module, through [`BarConfig::as_root`]; its `edge`,
/// `length`, `align`, `layer` and `exclusive` shape its layer surface.
#[derive(Debug, Clone, PartialEq)]
pub struct BarConfig {
    name: BarName,
    module: ModuleName,
    edge: Edge,
    size: BarSize,
    length: BarLength,
    align: BarAlign,
    margin: MarginConfig,
    layer: BarLayer,
    order: i32,
    exclusive: Exclusivity,
    visible: Visibility,
    keyboard: KeyboardMode,
    dismiss: Vec<DismissTrigger>,
    monitors: Option<MonitorPatterns>,
    options: ModuleOptions,
    modules: BTreeMap<String, ModuleOptions>,
    popup: PopupOverride,
    animation: ModuleOptions,
    rules: Vec<BarRule>,
    legacy_root: Option<RootConfig>,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self::named(BarName::main())
    }
}

impl BarConfig {
    /// A bar called `name` with every key at its default.
    #[must_use]
    pub fn named(name: BarName) -> Self {
        Self {
            name,
            module: ModuleName::new("bar"),
            edge: Edge::default(),
            size: BarSize::default(),
            length: BarLength::default(),
            align: BarAlign::default(),
            margin: MarginConfig::default(),
            layer: BarLayer::default(),
            order: 0,
            exclusive: Exclusivity::default(),
            visible: Visibility::default(),
            keyboard: KeyboardMode::default(),
            dismiss: Vec::new(),
            monitors: None,
            options: ModuleOptions::default(),
            modules: BTreeMap::new(),
            popup: PopupOverride::default(),
            animation: ModuleOptions::default(),
            rules: Vec::new(),
            legacy_root: None,
        }
    }

    /// The bar `[root]` stands for: `main`, with `root`'s script, height, margin and options, and
    /// `root` itself kept so the running bar sees every `[root]` key as before.
    #[must_use]
    pub fn from_root(root: RootConfig) -> Self {
        Self {
            module: root.name().clone(),
            size: BarSize::Pixels(root.height().value()),
            margin: *root.margin(),
            options: root.options().clone(),
            legacy_root: Some(root),
            ..Self::default()
        }
    }

    /// Whether `other` is the same bar, whichever way the file wrote it: `[root]` and the
    /// `[bar.main]` that replaces it are the same bar, though only the first remembers its `[root]`.
    #[must_use]
    pub fn is_same_bar_as(&self, other: &Self) -> bool {
        let bare = |bar: &Self| Self {
            legacy_root: None,
            ..bar.clone()
        };
        bare(self) == bare(other)
    }

    /// The settings of the single-bar model the running bar still reads: the `[root]` this bar
    /// came from when there was one, else the script, pixel height (30 for `"auto"`), margin and
    /// options of this bar.
    #[must_use]
    pub fn as_root(&self) -> RootConfig {
        let height = match self.size {
            BarSize::Pixels(pixels) => pixels,
            BarSize::Auto => BarSize::default_pixels(),
        };
        self.legacy_root
            .clone()
            .unwrap_or_default()
            .with_name(self.module.clone())
            .with_height(BarHeight::new(height))
            .with_margin(self.margin)
            .with_options(self.options.clone())
    }
}

/// Setters used while a `[bar.<name>]` table is converted; every key is optional and defaults on
/// its own, so each one is set on its own.
impl BarConfig {
    pub(crate) fn with_module(mut self, module: ModuleName) -> Self {
        self.module = module;
        self
    }
    /// This bar with `margin` around its surface.
    #[must_use]
    pub const fn with_margin(mut self, margin: MarginConfig) -> Self {
        self.margin = margin;
        self
    }
    /// This bar with `visible` as the state it starts in.
    #[must_use]
    pub const fn with_visible(mut self, visible: Visibility) -> Self {
        self.visible = visible;
        self
    }
    /// This bar taking keyboard focus as `keyboard` says.
    #[must_use]
    pub const fn with_keyboard(mut self, keyboard: KeyboardMode) -> Self {
        self.keyboard = keyboard;
        self
    }
    /// This bar closed by `dismiss`.
    #[must_use]
    pub fn with_dismiss(mut self, dismiss: Vec<DismissTrigger>) -> Self {
        self.dismiss = dismiss;
        self
    }
    pub(crate) fn with_options(mut self, options: ModuleOptions) -> Self {
        self.options = options;
        self
    }
    pub(crate) fn with_modules(mut self, modules: BTreeMap<String, ModuleOptions>) -> Self {
        self.modules = modules;
        self
    }
    /// This bar moving as the animation table `animation` says when it is shown and hidden.
    #[must_use]
    pub fn with_animation(mut self, animation: ModuleOptions) -> Self {
        self.animation = animation;
        self
    }
    /// This bar with `rules` as its `[[bar.<name>.rule]]` entries, in file order.
    #[must_use]
    pub fn with_rules(mut self, rules: Vec<BarRule>) -> Self {
        self.rules = rules;
        self
    }
}

/// Builders for the keys that shape the surface, for the callers that build a bar by hand.
impl BarConfig {
    /// This bar on `edge`.
    #[must_use]
    pub const fn with_edge(mut self, edge: Edge) -> Self {
        self.edge = edge;
        self
    }
    /// This bar `size` thick.
    #[must_use]
    pub const fn with_size(mut self, size: BarSize) -> Self {
        self.size = size;
        self
    }
    /// This bar extending `length` along its edge.
    #[must_use]
    pub const fn with_length(mut self, length: BarLength) -> Self {
        self.length = length;
        self
    }
    /// This bar aligned at `align` along its edge.
    #[must_use]
    pub const fn with_align(mut self, align: BarAlign) -> Self {
        self.align = align;
        self
    }
    /// This bar drawn on `layer`.
    #[must_use]
    pub const fn with_layer(mut self, layer: BarLayer) -> Self {
        self.layer = layer;
        self
    }
    /// This bar's popups using `popup` over the `[popup]` settings.
    #[must_use]
    pub const fn with_popup(mut self, popup: PopupOverride) -> Self {
        self.popup = popup;
        self
    }
    /// This bar opened only on the outputs `monitors` accepts, on every output when `None`.
    #[must_use]
    pub fn with_monitors(mut self, monitors: Option<MonitorPatterns>) -> Self {
        self.monitors = monitors;
        self
    }
    /// This bar placed at `order` inside its layer.
    #[must_use]
    pub const fn with_order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }
    /// This bar reserving its space as `exclusive` says.
    #[must_use]
    pub const fn with_exclusive(mut self, exclusive: Exclusivity) -> Self {
        self.exclusive = exclusive;
        self
    }
}

/// Getters, one per key.
impl BarConfig {
    /// The bar's name.
    #[must_use]
    pub const fn name(&self) -> &BarName {
        &self.name
    }
    /// The root module's script name, `bar` by default.
    #[must_use]
    pub const fn module(&self) -> &ModuleName {
        &self.module
    }
    /// The edge the bar sits on.
    #[must_use]
    pub const fn edge(&self) -> Edge {
        self.edge
    }
    /// The bar's thickness.
    #[must_use]
    pub const fn size(&self) -> BarSize {
        self.size
    }
    /// The bar's extent along its edge.
    #[must_use]
    pub const fn length(&self) -> BarLength {
        self.length
    }
    /// Where a shorter bar sits along its edge.
    #[must_use]
    pub const fn align(&self) -> BarAlign {
        self.align
    }
    /// The margins of the bar's surface.
    #[must_use]
    pub const fn margin(&self) -> &MarginConfig {
        &self.margin
    }
    /// The layer-shell layer.
    #[must_use]
    pub const fn layer(&self) -> BarLayer {
        self.layer
    }
    /// The bar's place inside its layer; lower reserves its zone first.
    #[must_use]
    pub const fn order(&self) -> i32 {
        self.order
    }
    /// Whether the bar reserves its space.
    #[must_use]
    pub const fn exclusive(&self) -> Exclusivity {
        self.exclusive
    }
    /// Whether the bar is shown at start.
    #[must_use]
    pub const fn visible(&self) -> Visibility {
        self.visible
    }
    /// How the bar takes keyboard focus.
    #[must_use]
    pub const fn keyboard(&self) -> KeyboardMode {
        self.keyboard
    }
    /// What closes the bar.
    #[must_use]
    pub fn dismiss(&self) -> &[DismissTrigger] {
        &self.dismiss
    }
    /// The output patterns the bar is limited to; `None` means every monitor.
    #[must_use]
    pub const fn monitors(&self) -> Option<&MonitorPatterns> {
        self.monitors.as_ref()
    }
    /// The root module's options, slot lists included.
    #[must_use]
    pub const fn options(&self) -> &ModuleOptions {
        &self.options
    }
    /// The names of the modules this bar configures under `[bar.<name>.modules]`, sorted.
    pub fn module_names(&self) -> impl Iterator<Item = &str> {
        self.modules.keys().map(String::as_str)
    }
    /// The options of this bar's instance of `module`, to merge over `[modules.<module>]`.
    #[must_use]
    pub fn module_options(&self, module: &str) -> Option<&ModuleOptions> {
        self.modules.get(module)
    }
    /// The `[bar.<name>.popup]` overrides of `[popup]`.
    #[must_use]
    pub const fn popup(&self) -> &PopupOverride {
        &self.popup
    }
    /// The animation table: `[animation]`, then `[bar.<name>.animation]`, then the matching rules,
    /// merged key by key and read by [`BarConfig::resolved_animation`].
    #[must_use]
    pub const fn animation(&self) -> &ModuleOptions {
        &self.animation
    }
    /// The `[[bar.<name>.rule]]` entries in file order.
    #[must_use]
    pub fn rules(&self) -> &[BarRule] {
        &self.rules
    }
}
