//! One named bar: the settings of a `[bar.<name>]` table.
use std::collections::BTreeMap;

use cranky_primitives::geometry::BarHeight;
use cranky_primitives::{ModuleName, ModuleOptions};

use super::bar_rule::BarRule;
use super::bar_types::{
    BarAlign, BarLayer, BarLength, BarName, BarSize, DismissTrigger, Edge, Exclusivity, InputMode,
    KeyboardMode, MonitorPatterns, Visibility,
};
use super::margin::MarginConfig;
use super::placement::Placement;
use super::style::{Paint, PopupOverride};

/// A persistent bar or a drawer: one entity, told apart only by its values.
///
/// Until the issues that give each key its behaviour land, only `module`, `size`, `margin` and
/// the options reach the running bar's root module; its `edge`, `length`, `align`, `layer` and
/// `exclusive` shape its layer surface.
#[derive(Debug, Clone, PartialEq)]
pub struct BarConfig {
    name: BarName,
    module: ModuleName,
    placement: Placement,
    margin: MarginConfig,
    layer: BarLayer,
    order: i32,
    exclusive: Exclusivity,
    paint: Paint,
    visible: Visibility,
    keyboard: KeyboardMode,
    input: InputMode,
    dismiss: Vec<DismissTrigger>,
    monitors: Option<MonitorPatterns>,
    options: ModuleOptions,
    modules: BTreeMap<String, ModuleOptions>,
    popup: PopupOverride,
    animation: ModuleOptions,
    rules: Vec<BarRule>,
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
            placement: Placement::default(),
            margin: MarginConfig::default(),
            layer: BarLayer::default(),
            order: 0,
            exclusive: Exclusivity::default(),
            paint: Paint::default(),
            visible: Visibility::default(),
            keyboard: KeyboardMode::default(),
            input: InputMode::default(),
            dismiss: Vec::new(),
            monitors: None,
            options: ModuleOptions::default(),
            modules: BTreeMap::new(),
            popup: PopupOverride::default(),
            animation: ModuleOptions::default(),
            rules: Vec::new(),
        }
    }

    /// The pixels the bar is thick: its `size`, or the default thickness for `"auto"`.
    #[must_use]
    pub fn height(&self) -> BarHeight {
        match self.placement.bar_size() {
            BarSize::Pixels(pixels) => BarHeight::new(pixels),
            BarSize::Auto => BarHeight::new(BarSize::default_pixels()),
        }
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
    /// This bar taking the pointer where `input` says.
    #[must_use]
    pub const fn with_input(mut self, input: InputMode) -> Self {
        self.input = input;
        self
    }
    /// This bar closed by `dismiss`.
    #[must_use]
    pub fn with_dismiss(mut self, dismiss: Vec<DismissTrigger>) -> Self {
        self.dismiss = dismiss;
        self
    }
    /// This bar with `options` as the options of its root module, slot lists included.
    #[must_use]
    pub fn with_options(mut self, options: ModuleOptions) -> Self {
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
    pub fn with_edge(self, edge: Edge) -> Self {
        let bar = (self.size(), self.length());
        let align = self.align();
        self.with_placement(Placement::of_bar(edge, bar, align))
    }
    /// This bar `size` thick.
    #[must_use]
    pub fn with_size(self, size: BarSize) -> Self {
        let bar = (size, self.length());
        let (edge, align) = (self.edge(), self.align());
        self.with_placement(Placement::of_bar(edge, bar, align))
    }
    /// This bar extending `length` along its edge.
    #[must_use]
    pub fn with_length(self, length: BarLength) -> Self {
        let bar = (self.size(), length);
        let (edge, align) = (self.edge(), self.align());
        self.with_placement(Placement::of_bar(edge, bar, align))
    }
    /// This bar aligned at `align` along its edge.
    #[must_use]
    pub fn with_align(self, align: BarAlign) -> Self {
        let bar = (self.size(), self.length());
        let edge = self.edge();
        self.with_placement(Placement::of_bar(edge, bar, align))
    }
    /// This surface placed as `placement` says.
    #[must_use]
    pub const fn with_placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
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
    /// This bar painting its modules as `paint` says.
    #[must_use]
    pub const fn with_paint(mut self, paint: Paint) -> Self {
        self.paint = paint;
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
    /// Where the surface sits and how large it is.
    #[must_use]
    pub const fn placement(&self) -> &Placement {
        &self.placement
    }
    /// The edge the bar sits on; the top for a surface at the centre.
    #[must_use]
    pub fn edge(&self) -> Edge {
        self.placement.edge()
    }
    /// The bar's thickness, `auto` for one that is not a number of pixels.
    #[must_use]
    pub fn size(&self) -> BarSize {
        self.placement.bar_size()
    }
    /// The bar's extent along its edge.
    #[must_use]
    pub fn length(&self) -> BarLength {
        self.placement.bar_length()
    }
    /// Where a shorter bar sits along its edge.
    #[must_use]
    pub fn align(&self) -> BarAlign {
        self.placement.bar_align()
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
    /// Whether the bar's modules are painted into the bar's one buffer or each get a subsurface.
    #[must_use]
    pub const fn paint(&self) -> Paint {
        self.paint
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
    /// Where the bar takes the pointer.
    #[must_use]
    pub const fn input(&self) -> InputMode {
        self.input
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
    pub(crate) const fn modules(&self) -> &BTreeMap<String, ModuleOptions> {
        &self.modules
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
