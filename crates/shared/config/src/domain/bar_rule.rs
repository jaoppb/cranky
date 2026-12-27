//! One `[[bar.<name>.rule]]` entry: the conditions that select it and the surface keys it
//! overrides.
use std::collections::BTreeMap;

use cranky_primitives::{ModuleOptions, MonitorFocus};

use super::bar::BarConfig;
use super::bar_types::{
    BarAlign, BarLayer, BarLength, BarSize, DismissTrigger, Edge, Exclusivity, InputMode,
    KeyboardMode, MonitorPatterns, accepts_output,
};
use super::margin::PartialMarginConfig;
use super::placement::{Anchor, Extent, Extents, Placement};
use super::style::{Paint, PopupOverride};

/// The keys of a bar a rule may override, each `None` when the rule leaves it alone.
///
/// `visible`, `module` and `monitors` are not here: the first two are not per monitor, and
/// `monitors` is a rule's condition. `options` and `modules` are content: they never go through
/// [`BarOverrides::apply_to`], which keeps only the keys of the surface, but through
/// [`BarOverrides::apply_content`], always.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BarOverrides {
    edge: Option<Edge>,
    size: Option<BarSize>,
    length: Option<BarLength>,
    align: Option<BarAlign>,
    anchor: Option<Anchor>,
    width: Option<Extent>,
    height: Option<Extent>,
    corner_edge: Option<Edge>,
    margin: Option<PartialMarginConfig>,
    layer: Option<BarLayer>,
    order: Option<i32>,
    exclusive: Option<Exclusivity>,
    paint: Option<Paint>,
    keyboard: Option<KeyboardMode>,
    input: Option<InputMode>,
    dismiss: Option<Vec<DismissTrigger>>,
    popup: PopupOverride,
    animation: ModuleOptions,
    options: ModuleOptions,
    modules: BTreeMap<String, ModuleOptions>,
}

/// Setters for the keys a rule overrides.
impl BarOverrides {
    /// These overrides moving the bar to `edge`.
    #[must_use]
    pub const fn with_edge(mut self, edge: Edge) -> Self {
        self.edge = Some(edge);
        self
    }
    /// These overrides making the bar `size` thick.
    #[must_use]
    pub const fn with_size(mut self, size: BarSize) -> Self {
        self.size = Some(size);
        self
    }
    /// These overrides making the bar `length` long.
    #[must_use]
    pub const fn with_length(mut self, length: BarLength) -> Self {
        self.length = Some(length);
        self
    }
    /// These overrides aligning the bar at `align`.
    #[must_use]
    pub const fn with_align(mut self, align: BarAlign) -> Self {
        self.align = Some(align);
        self
    }
    /// These overrides anchoring the surface at `anchor`.
    #[must_use]
    pub const fn with_anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = Some(anchor);
        self
    }
    /// These overrides making the surface `width` wide.
    #[must_use]
    pub const fn with_width(mut self, width: Extent) -> Self {
        self.width = Some(width);
        self
    }
    /// These overrides making the surface `height` high.
    #[must_use]
    pub const fn with_height(mut self, height: Extent) -> Self {
        self.height = Some(height);
        self
    }
    /// These overrides giving a corner surface the edge `edge`.
    #[must_use]
    pub const fn with_corner_edge(mut self, edge: Edge) -> Self {
        self.corner_edge = Some(edge);
        self
    }
    /// These overrides changing only the margin sides `margin` sets.
    #[must_use]
    pub const fn with_margin(mut self, margin: PartialMarginConfig) -> Self {
        self.margin = Some(margin);
        self
    }
    /// These overrides drawing the bar on `layer`.
    #[must_use]
    pub const fn with_layer(mut self, layer: BarLayer) -> Self {
        self.layer = Some(layer);
        self
    }
    /// These overrides placing the bar at `order` inside its layer.
    #[must_use]
    pub const fn with_order(mut self, order: i32) -> Self {
        self.order = Some(order);
        self
    }
    /// These overrides reserving the bar's space as `exclusive` says.
    #[must_use]
    pub const fn with_exclusive(mut self, exclusive: Exclusivity) -> Self {
        self.exclusive = Some(exclusive);
        self
    }
    /// These overrides painting the bar's modules as `paint` says.
    #[must_use]
    pub const fn with_paint(mut self, paint: Paint) -> Self {
        self.paint = Some(paint);
        self
    }
    /// These overrides taking keyboard focus as `keyboard` says.
    #[must_use]
    pub const fn with_keyboard(mut self, keyboard: KeyboardMode) -> Self {
        self.keyboard = Some(keyboard);
        self
    }
    /// These overrides taking the pointer where `input` says.
    #[must_use]
    pub const fn with_input(mut self, input: InputMode) -> Self {
        self.input = Some(input);
        self
    }
    /// These overrides replacing the bar's `dismiss` list.
    #[must_use]
    pub fn with_dismiss(mut self, dismiss: Vec<DismissTrigger>) -> Self {
        self.dismiss = Some(dismiss);
        self
    }
    /// These overrides laying the `offset` and `embed` `popup` sets over the bar's own.
    #[must_use]
    pub const fn with_popup(mut self, popup: PopupOverride) -> Self {
        self.popup = popup;
        self
    }
    /// These overrides laying `animation` key by key over the bar's animation table.
    #[must_use]
    pub fn with_animation(mut self, animation: ModuleOptions) -> Self {
        self.animation = animation;
        self
    }
}

/// Setters for the content keys, which a rule may hold only when it states `monitors` and not
/// `focused`.
impl BarOverrides {
    /// These overrides laying `options` key by key over the options of the bar's root module.
    #[must_use]
    pub fn with_options(mut self, options: ModuleOptions) -> Self {
        self.options = options;
        self
    }
    /// These overrides laying each of `modules` key by key over the bar's options of the module of
    /// the same name.
    #[must_use]
    pub fn with_modules(mut self, modules: BTreeMap<String, ModuleOptions>) -> Self {
        self.modules = modules;
        self
    }
    /// Whether these overrides change what the bar's modules are given: its content.
    #[must_use]
    pub fn has_content(&self) -> bool {
        !self.options.is_empty() || !self.modules.is_empty()
    }

    /// `bar` with the content of these overrides laid over its own: tables merge key by key, a
    /// scalar or an array replaces. It does not look at the surface keys.
    #[must_use]
    pub fn apply_content(&self, bar: BarConfig) -> BarConfig {
        let options = self.options.merged_over(bar.options());
        let mut modules = bar.modules().clone();
        for (name, layer) in &self.modules {
            let merged = modules
                .get(name)
                .map_or_else(|| layer.clone(), |base| layer.merged_over(base));
            modules.insert(name.clone(), merged);
        }
        bar.with_options(options).with_modules(modules)
    }
}

impl BarOverrides {
    /// The `dismiss` list these overrides replace the bar's with, when they set one.
    #[must_use]
    pub fn dismiss(&self) -> Option<&[DismissTrigger]> {
        self.dismiss.as_deref()
    }

    /// `bar` with these overrides laid over it: scalars and `dismiss` replace, `margin`, `popup`
    /// and `animation` merge key by key.
    #[must_use]
    pub fn apply_to(&self, bar: BarConfig) -> BarConfig {
        let bar = self.apply_surface(bar);
        let bar = self.apply_input(bar);
        let margin = self.margin.as_ref().map_or_else(
            || *bar.margin(),
            |partial| bar.margin().with_partial_overrides(partial),
        );
        let popup = bar.popup().overridden_by(&self.popup);
        let animation = self.animation.merged_over(bar.animation());
        bar.with_margin(margin)
            .with_popup(popup)
            .with_animation(animation)
    }

    /// `bar` with the keys that say where it sits and how it is stacked.
    fn apply_surface(&self, bar: BarConfig) -> BarConfig {
        let placement = self.placement(bar.placement());
        let layer = self.layer.unwrap_or_else(|| bar.layer());
        let order = self.order.unwrap_or_else(|| bar.order());
        let exclusive = self.exclusive.unwrap_or_else(|| bar.exclusive());
        let paint = self.paint.unwrap_or_else(|| bar.paint());
        bar.with_placement(placement)
            .with_layer(layer)
            .with_order(order)
            .with_exclusive(exclusive)
            .with_paint(paint)
    }

    /// `placement` moved and sized by the keys of these overrides: a bar rule's, read on the
    /// bar `placement` stands for, or a surface rule's.
    fn placement(&self, placement: &Placement) -> Placement {
        let is_bar = self.edge.is_some()
            || self.size.is_some()
            || self.length.is_some()
            || self.align.is_some();
        if is_bar {
            return Placement::of_bar(
                self.edge.unwrap_or_else(|| placement.edge()),
                (
                    self.size.unwrap_or_else(|| placement.bar_size()),
                    self.length.unwrap_or_else(|| placement.bar_length()),
                ),
                self.align.unwrap_or_else(|| placement.bar_align()),
            );
        }
        self.surface_placement(placement)
    }

    /// `placement` with the `anchor`, `width`, `height` and `edge` of a surface rule.
    fn surface_placement(&self, placement: &Placement) -> Placement {
        let unmoved = self.anchor.is_none() && self.width.is_none() && self.height.is_none();
        if unmoved && self.corner_edge.is_none() {
            return *placement;
        }
        let extents = Extents::new(
            self.width.unwrap_or_else(|| placement.extents().width()),
            self.height.unwrap_or_else(|| placement.extents().height()),
        );
        Placement::new(self.anchor.unwrap_or_else(|| placement.anchor()), extents)
            .with_corner_edge(self.corner_edge.or_else(|| placement.corner_edge()))
    }

    /// `bar` with the keys that say how it takes input and what closes it.
    fn apply_input(&self, bar: BarConfig) -> BarConfig {
        let keyboard = self.keyboard.unwrap_or_else(|| bar.keyboard());
        let dismiss = self
            .dismiss
            .clone()
            .unwrap_or_else(|| bar.dismiss().to_vec());
        let input = self.input.unwrap_or_else(|| bar.input());
        bar.with_keyboard(keyboard)
            .with_dismiss(dismiss)
            .with_input(input)
    }
}

/// A `[[bar.<name>.rule]]`: it applies to a monitor when every condition it states holds.
#[derive(Debug, Clone, PartialEq)]
pub struct BarRule {
    monitors: Option<MonitorPatterns>,
    focused: Option<MonitorFocus>,
    overrides: BarOverrides,
}

impl BarRule {
    /// A rule with these conditions, or `None` when it states neither, since it would apply
    /// everywhere and belongs in the bar itself.
    #[must_use]
    pub fn new(
        monitors: Option<MonitorPatterns>,
        focused: Option<MonitorFocus>,
        overrides: BarOverrides,
    ) -> Option<Self> {
        if monitors.is_none() && focused.is_none() {
            return None;
        }
        Some(Self {
            monitors,
            focused,
            overrides,
        })
    }

    /// Whether this rule applies to the output `output` while it has `focus`.
    #[must_use]
    pub fn matches(&self, output: &str, focus: MonitorFocus) -> bool {
        accepts_output(self.monitors.as_ref(), output)
            && self.focused.is_none_or(|wanted| wanted == focus)
    }

    /// The output patterns this rule is limited to, `None` when it does not name outputs.
    #[must_use]
    pub const fn monitors(&self) -> Option<&MonitorPatterns> {
        self.monitors.as_ref()
    }

    /// The focus state this rule requires, `None` when it does not look at focus.
    #[must_use]
    pub const fn focused(&self) -> Option<MonitorFocus> {
        self.focused
    }

    /// Whether this rule sets content for the outputs its `monitors` name: it does not look at
    /// focus, and so splits the bar's outputs into variants.
    #[must_use]
    pub fn is_content(&self) -> bool {
        self.focused.is_none() && self.overrides.has_content()
    }

    /// The keys this rule overrides.
    #[must_use]
    pub const fn overrides(&self) -> &BarOverrides {
        &self.overrides
    }
}
