//! The bar's pure model: its laid-out module bounds and slot packing, and which surface a module's
//! own subsurface is parented to.
use cranky_config::domain::{BarConfig, Config};
use cranky_primitives::geometry::Position;
use cranky_primitives::geometry::{BarWidth, Rect};
use cranky_primitives::{
    BarName, ChildBounds, ModuleId, ModuleKey, ModuleName, MonitorId, geometry::Size,
};
use cranky_primitives::{BarVariant, ContentVariant, DynamicValue};
use std::collections::{BTreeMap, HashMap};

/// A module's id with its laid-out bounds; only tests build it.
#[derive(Debug)]
pub struct ModuleLayout {
    id: ModuleId,
    bounds: Rect,
}

impl ModuleLayout {
    /// The module the bounds belong to.
    #[must_use]
    pub const fn id(&self) -> ModuleId {
        self.id
    }

    /// The rect the module occupies on the bar.
    #[must_use]
    pub const fn bounds(&self) -> &Rect {
        &self.bounds
    }
}

/// The bar a test lays out modules on: the monitor it is on and its width.
#[derive(Debug)]
pub struct MonitorBar {
    bar: BarName,
    monitor: MonitorId,
    width: BarWidth,
}

impl MonitorBar {
    /// The bar on `monitor`, `width` logical pixels wide.
    #[must_use]
    pub fn new(monitor: MonitorId, width: BarWidth) -> Self {
        Self {
            bar: BarName::main(),
            monitor,
            width,
        }
    }

    /// This bar as the bar called `bar`, `main` unless named.
    #[must_use]
    pub fn named(mut self, bar: BarName) -> Self {
        self.bar = bar;
        self
    }
}

/// The snapshot of app state the display server renders from: the config, the modules and their
/// names, and each monitor's module sizes and layouts.
#[derive(Debug)]
pub struct AppReadModel {
    config: Config,
    /// The root of every content variant of every bar, by bar name and variant.
    root_modules: BTreeMap<(BarName, ContentVariant), ModuleId>,
    module_ids: Vec<ModuleId>,
    module_names: HashMap<ModuleId, ModuleName>,
    name_to_ids: HashMap<ModuleName, Vec<ModuleId>>,
    /// This module's full `(name, instance_id)` identity, mirroring
    /// `ModuleRegistry::module_keys` — needed wherever a lookup must
    /// distinguish two same-named embedding sites.
    module_keys: HashMap<ModuleId, ModuleKey>,
    module_sizes: HashMap<MonitorId, HashMap<ModuleId, Size>>,
    computed_layouts: HashMap<MonitorId, HashMap<ModuleId, ChildBounds>>,
}

impl AppReadModel {
    /// A read model of `config` with the roots of its bars and no other module.
    #[must_use]
    pub fn new(
        config: Config,
        root_modules: BTreeMap<(BarName, ContentVariant), ModuleId>,
    ) -> Self {
        Self {
            config,
            root_modules,
            module_ids: Vec::new(),
            module_names: HashMap::new(),
            name_to_ids: HashMap::new(),
            module_keys: HashMap::new(),
            module_sizes: HashMap::new(),
            computed_layouts: HashMap::new(),
        }
    }

    /// The configuration the bar is rendered from.
    #[must_use]
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// The module each content variant of each bar itself runs as, by bar name and variant.
    #[must_use]
    pub const fn root_modules(&self) -> &BTreeMap<(BarName, ContentVariant), ModuleId> {
        &self.root_modules
    }

    /// The content variant of `bar` on the output `output`: the one its content rules give that
    /// name, the default for a bar the config does not have.
    #[must_use]
    pub fn variant_on(&self, bar: &BarName, output: &MonitorId) -> ContentVariant {
        self.config
            .bars()
            .get(bar)
            .map_or_else(ContentVariant::none, |config| {
                config.content_variant(output.as_str())
            })
    }

    /// The root of `bar` on the output `output`: the one of the variant that output runs.
    #[must_use]
    pub fn root_on(&self, bar: &BarName, output: &MonitorId) -> Option<ModuleId> {
        let variant = self.variant_on(bar, output);
        self.root_modules.get(&(bar.clone(), variant)).copied()
    }

    /// Whether the module `id` belongs to `variant` of `bar`; a module whose key is unknown is
    /// taken to.
    fn is_in_variant(&self, id: ModuleId, home: &BarVariant) -> bool {
        self.module_keys
            .get(&id)
            .is_none_or(|key| key.bar() == home.bar() && key.variant() == home.variant())
    }

    /// The ids of every loaded module.
    #[must_use]
    pub fn module_ids(&self) -> &[ModuleId] {
        &self.module_ids
    }

    /// Records the ids of every loaded module.
    pub fn set_module_ids(&mut self, module_ids: Vec<ModuleId>) {
        self.module_ids = module_ids;
    }

    /// The name of each loaded module.
    #[must_use]
    pub const fn module_names(&self) -> &HashMap<ModuleId, ModuleName> {
        &self.module_names
    }

    /// Records the name of each loaded module.
    pub fn set_module_names(&mut self, module_names: HashMap<ModuleId, ModuleName>) {
        self.module_names = module_names;
    }

    /// The ids loaded under each module name.
    #[must_use]
    pub const fn name_to_ids(&self) -> &HashMap<ModuleName, Vec<ModuleId>> {
        &self.name_to_ids
    }

    /// Records the ids loaded under each module name.
    pub fn set_name_to_ids(&mut self, name_to_ids: HashMap<ModuleName, Vec<ModuleId>>) {
        self.name_to_ids = name_to_ids;
    }

    /// The full `(name, instance_id)` identity of each loaded module.
    #[must_use]
    pub const fn module_keys(&self) -> &HashMap<ModuleId, ModuleKey> {
        &self.module_keys
    }

    /// Records the full identity of each loaded module.
    pub fn set_module_keys(&mut self, module_keys: HashMap<ModuleId, ModuleKey>) {
        self.module_keys = module_keys;
    }

    /// The size each module reported on each monitor.
    #[must_use]
    pub const fn module_sizes(&self) -> &HashMap<MonitorId, HashMap<ModuleId, Size>> {
        &self.module_sizes
    }

    /// Replaces the sizes the modules reported.
    pub fn set_module_sizes(&mut self, module_sizes: HashMap<MonitorId, HashMap<ModuleId, Size>>) {
        self.module_sizes = module_sizes;
    }

    /// The sizes the modules reported, for the app to update as reports arrive.
    pub const fn module_sizes_mut(&mut self) -> &mut HashMap<MonitorId, HashMap<ModuleId, Size>> {
        &mut self.module_sizes
    }

    /// The bounds computed for each embedded module on each monitor.
    #[must_use]
    pub const fn computed_layouts(&self) -> &HashMap<MonitorId, HashMap<ModuleId, ChildBounds>> {
        &self.computed_layouts
    }

    /// The computed bounds, for the app to update as layouts arrive.
    pub const fn computed_layouts_mut(
        &mut self,
    ) -> &mut HashMap<MonitorId, HashMap<ModuleId, ChildBounds>> {
        &mut self.computed_layouts
    }

    /// Replaces the configuration the bar is rendered from.
    pub fn set_config(&mut self, config: Config) {
        self.config = config;
    }

    /// Records the root of every bar.
    pub fn set_root_modules(
        &mut self,
        root_modules: BTreeMap<(BarName, ContentVariant), ModuleId>,
    ) {
        self.root_modules = root_modules;
    }

    /// The layout of the bar's modules on `bar`, in slot order, as `bar_config` lays them out.
    #[must_use]
    pub fn calculate_layout(&self, bar: &MonitorBar, bar_config: &BarConfig) -> Vec<ModuleLayout> {
        let bar_height = bar_config.height().value();
        let bar_width = bar.width.value();
        let root_size = Size::new(bar_width, bar_height);
        let mut layouts: Vec<ModuleLayout> = self.root_layout(bar, root_size).into_iter().collect();
        if let Some(computed) = self.computed_layouts_on(bar) {
            layouts.extend(computed);
            return layouts;
        }

        let home = BarVariant::new(bar.bar.clone(), self.variant_on(&bar.bar, &bar.monitor));
        let content = self.variant_content(&home, bar_config);
        let row = SlotRow {
            model: self,
            home: &home,
            bar_config: &content,
            monitor: &bar.monitor,
            height: i32::try_from(bar_height).unwrap_or(0),
            width: i32::try_from(bar_width).unwrap_or(0),
        };
        layouts.extend(row.pack_left(row.slot_module_ids("left")));
        layouts.extend(row.pack_right(row.slot_module_ids("right")));
        layouts.extend(row.pack_center(row.slot_module_ids("center")));
        layouts
    }

    /// The bar of `home` with the content of its variant laid over it: what the variant's root
    /// places. `fallback` stands in for a bar the config does not have.
    fn variant_content(&self, home: &BarVariant, fallback: &BarConfig) -> BarConfig {
        self.config
            .bars()
            .get(home.bar())
            .map_or_else(|| fallback.clone(), |bar| bar.in_variant(home.variant()))
    }

    /// The root of `bar` on its monitor over the whole `size` bar, if it has a root there.
    #[must_use]
    pub fn root_layout(&self, bar: &MonitorBar, size: Size) -> Option<ModuleLayout> {
        self.root_on(&bar.bar, &bar.monitor).map(|id| ModuleLayout {
            id,
            bounds: Rect::new(Position::new(0, 0), size),
        })
    }

    /// Every module of `bar` but its root laid out on its monitor, if layouts were computed for
    /// it.
    #[must_use]
    pub fn computed_layouts_on(&self, bar: &MonitorBar) -> Option<Vec<ModuleLayout>> {
        let mon_layouts = self.computed_layouts.get(&bar.monitor)?;
        let root = self.root_on(&bar.bar, &bar.monitor);
        let home = BarVariant::new(bar.bar.clone(), self.variant_on(&bar.bar, &bar.monitor));
        let layouts = mon_layouts
            .iter()
            .filter(|&(id, _)| Some(*id) != root && self.is_in_variant(*id, &home))
            .map(|(&id, &bounds)| ModuleLayout {
                id,
                bounds: bounds.rect(),
            });
        Some(layouts.collect())
    }
}

/// One bar's row for the test layout: modules packed from the left, from
/// the right and in the centre, each centred vertically.
struct SlotRow<'a> {
    model: &'a AppReadModel,
    home: &'a BarVariant,
    bar_config: &'a BarConfig,
    monitor: &'a MonitorId,
    height: i32,
    width: i32,
}

impl SlotRow<'_> {
    const GAP: i32 = 8;
    const PADDING: i32 = 8;

    /// The modules named in the root option `key`, in order, each name standing for every
    /// instance it has in this row's bar.
    fn slot_module_ids(&self, key: &str) -> Vec<ModuleId> {
        let Some(DynamicValue::Array(values)) = self.bar_config.options().get(key) else {
            return Vec::new();
        };
        values
            .iter()
            .filter_map(DynamicValue::as_str)
            .filter_map(|name| self.model.name_to_ids.get(&ModuleName::new(name)))
            .flatten()
            .copied()
            .filter(|&id| self.model.is_in_variant(id, self.home))
            .collect()
    }

    /// `id`'s size on this row's monitor, zero when it reported none.
    fn size_of(&self, id: ModuleId) -> Size {
        self.model
            .module_sizes
            .get(self.monitor)
            .and_then(|sizes| sizes.get(&id))
            .copied()
            .unwrap_or(Size::new(0, 0))
    }

    /// `id` with its left edge at `x`, centred vertically, and its width.
    fn place(&self, id: ModuleId, x: i32) -> (ModuleLayout, i32) {
        let size = self.size_of(id);
        let mod_height = i32::try_from(size.height()).unwrap_or(0);
        let mod_width = i32::try_from(size.width()).unwrap_or(0);
        let y = self.height.saturating_sub(mod_height).max(0) / 2;
        let bounds = Rect::new(Position::new(x, y), size);
        (ModuleLayout { id, bounds }, mod_width)
    }

    /// `ids` side by side from `x`, a gap apart.
    fn pack_from(&self, ids: Vec<ModuleId>, x: i32) -> Vec<ModuleLayout> {
        let mut next_x = x;
        ids.into_iter()
            .map(|id| {
                let (layout, mod_width) = self.place(id, next_x);
                next_x = next_x.saturating_add(mod_width).saturating_add(Self::GAP);
                layout
            })
            .collect()
    }

    fn pack_left(&self, ids: Vec<ModuleId>) -> Vec<ModuleLayout> {
        self.pack_from(ids, Self::PADDING)
    }

    /// `ids` side by side, the last one against the right padding.
    fn pack_right(&self, ids: Vec<ModuleId>) -> Vec<ModuleLayout> {
        let mut right_x = self.width.saturating_sub(Self::PADDING);
        let mut layouts: Vec<ModuleLayout> = ids
            .into_iter()
            .rev()
            .map(|id| {
                let width = i32::try_from(self.size_of(id).width()).unwrap_or(0);
                right_x = right_x.saturating_sub(width);
                let (layout, _) = self.place(id, right_x);
                right_x = right_x.saturating_sub(Self::GAP);
                layout
            })
            .collect();
        layouts.reverse();
        layouts
    }

    /// `ids` side by side, centred on the bar as one block.
    fn pack_center(&self, ids: Vec<ModuleId>) -> Vec<ModuleLayout> {
        let widths = ids
            .iter()
            .map(|&id| i32::try_from(self.size_of(id).width()).unwrap_or(0))
            .fold(0_i32, i32::saturating_add);
        let gap_count = i32::try_from(ids.len().saturating_sub(1)).unwrap_or(0);
        let center_width = widths.saturating_add(gap_count.saturating_mul(Self::GAP));
        self.pack_from(ids, (self.width.saturating_sub(center_width)) / 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::{BarSize, BarsConfig};
    use cranky_primitives::{ModuleOptions, SizeConstraint};

    const BAR_WIDTH: u32 = 1000;
    const BAR_HEIGHT: u32 = 30;

    /// A read model whose bar declares `slots` (slot name to module names),
    /// with module `n` (1-based, in declaration order) reporting `sizes[n-1]`
    /// on `DP-1`.
    fn model(slots: &[(&str, &[&str])], sizes: &[Size]) -> AppReadModel {
        let mut options = HashMap::new();
        let mut name_to_ids = HashMap::new();
        for (slot, names) in slots {
            let values = names.iter().map(|name| DynamicValue::from(*name)).collect();
            options.insert((*slot).to_string(), DynamicValue::Array(values));
        }
        let declared = slots.iter().flat_map(|(_, names)| names.iter());
        for (id, name) in (1_u32..).zip(declared) {
            name_to_ids.insert(ModuleName::new(*name), vec![ModuleId::new(id)]);
        }
        let bar = BarConfig::default()
            .with_size(BarSize::Pixels(BAR_HEIGHT))
            .with_options(ModuleOptions::new(options));
        let config = Config::default().with_bars(BarsConfig::new(vec![bar]));
        let mut read_model = AppReadModel::new(config, BTreeMap::new());
        read_model.name_to_ids = name_to_ids;
        let reported = (1_u32..)
            .zip(sizes)
            .map(|(id, size)| (ModuleId::new(id), *size))
            .collect();
        read_model
            .module_sizes
            .insert(MonitorId::new("DP-1"), reported);
        read_model
    }

    fn placed(read_model: &AppReadModel, monitor: &str) -> Vec<(ModuleId, Rect)> {
        read_model
            .calculate_layout(
                &MonitorBar::new(MonitorId::new(monitor), BarWidth::new(BAR_WIDTH)),
                read_model.config().bars().running(),
            )
            .iter()
            .map(|layout| (layout.id(), *layout.bounds()))
            .collect()
    }

    fn rect(x: i32, y: i32, size: Size) -> Rect {
        Rect::new(Position::new(x, y), size)
    }

    #[test]
    fn center_slot_is_centred_as_one_block_with_gaps_between_modules() {
        let (first, second) = (Size::new(100, 10), Size::new(60, 20));
        let read_model = model(&[("center", &["a", "b"])], &[first, second]);

        // Block width is 100 + 8 + 60 = 168, so it starts at (1000 - 168) / 2.
        assert_eq!(
            placed(&read_model, "DP-1"),
            vec![
                (ModuleId::new(1), rect(416, 10, first)),
                (ModuleId::new(2), rect(524, 5, second)),
            ]
        );
    }

    #[test]
    fn right_slot_is_packed_against_the_right_edge_in_declaration_order() {
        let (first, second) = (Size::new(100, 30), Size::new(60, 30));
        let read_model = model(&[("right", &["a", "b"])], &[first, second]);

        assert_eq!(
            placed(&read_model, "DP-1"),
            vec![
                (ModuleId::new(1), rect(824, 0, first)),
                (ModuleId::new(2), rect(932, 0, second)),
            ]
        );
    }

    #[test]
    fn module_that_has_not_reported_a_size_is_placed_with_an_empty_box() {
        let read_model = model(&[("left", &["a", "b"])], &[Size::new(100, 10)]);

        // "b" has no report on DP-1; nothing has one on DP-2.
        assert_eq!(
            placed(&read_model, "DP-1"),
            vec![
                (ModuleId::new(1), rect(8, 10, Size::new(100, 10))),
                (ModuleId::new(2), rect(116, 15, Size::new(0, 0))),
            ]
        );
        assert_eq!(
            placed(&read_model, "DP-2"),
            vec![
                (ModuleId::new(1), rect(8, 15, Size::new(0, 0))),
                (ModuleId::new(2), rect(16, 15, Size::new(0, 0))),
            ]
        );
    }

    #[test]
    fn root_module_always_spans_the_whole_bar() {
        let mut read_model = model(&[], &[]);
        read_model.root_modules =
            BTreeMap::from([((BarName::main(), ContentVariant::none()), ModuleId::new(9))]);

        assert_eq!(
            placed(&read_model, "DP-1"),
            vec![(
                ModuleId::new(9),
                rect(0, 0, Size::new(BAR_WIDTH, BAR_HEIGHT))
            )]
        );
    }

    #[test]
    fn computed_layouts_replace_the_slot_fallback_on_their_monitor_only() {
        let mut read_model = model(&[("left", &["a"])], &[Size::new(100, 10)]);
        let root = ModuleId::new(9);
        read_model.root_modules =
            BTreeMap::from([((BarName::main(), ContentVariant::none()), root)]);
        let computed = rect(300, 4, Size::new(40, 12));
        let bounds = |child_rect| ChildBounds::new(child_rect, SizeConstraint::none());
        read_model.computed_layouts.insert(
            MonitorId::new("DP-1"),
            HashMap::from([
                (ModuleId::new(1), bounds(computed)),
                // The root's own entry never overrides its full-bar box.
                (root, bounds(rect(1, 1, Size::new(1, 1)))),
            ]),
        );
        let full_bar = rect(0, 0, Size::new(BAR_WIDTH, BAR_HEIGHT));

        assert_eq!(
            placed(&read_model, "DP-1"),
            vec![(root, full_bar), (ModuleId::new(1), computed)]
        );
        // DP-2 has no computed layout, so it still gets the slot fallback.
        assert_eq!(
            placed(&read_model, "DP-2"),
            vec![
                (root, full_bar),
                (ModuleId::new(1), rect(8, 15, Size::new(0, 0)))
            ]
        );
    }

    #[test]
    fn each_bar_lays_out_its_own_root() {
        let mut read_model = model(&[], &[]);
        let side = BarName::new("side").unwrap();
        read_model.root_modules = BTreeMap::from([
            ((side.clone(), ContentVariant::none()), ModuleId::new(4)),
            ((BarName::main(), ContentVariant::none()), ModuleId::new(9)),
        ]);
        let full = Size::new(BAR_WIDTH, BAR_HEIGHT);

        let root_of = |bar: BarName| {
            let on_bar = MonitorBar::new(MonitorId::new("DP-1"), BarWidth::new(1)).named(bar);
            read_model
                .root_layout(&on_bar, full)
                .map(|layout| layout.id())
        };

        assert_eq!(root_of(BarName::main()), Some(ModuleId::new(9)));
        assert_eq!(root_of(side), Some(ModuleId::new(4)));
        assert_eq!(root_of(BarName::new("other").unwrap()), None);
    }

    /// A read model of the bar `main`, whose own slot list is `["calendar"]` and whose rule gives
    /// `DP-2` `["clock"]`. The plain variant has the calendar (id 3) and a clock (id 2), the one of
    /// the rule a clock of its own (id 1).
    fn model_with_a_content_rule() -> AppReadModel {
        use cranky_config::domain::{BarOverrides, BarRule, MonitorPatterns};
        let list = |name: &str| {
            let items = vec![DynamicValue::from(name)];
            let left = HashMap::from([("left".to_string(), DynamicValue::Array(items))]);
            ModuleOptions::new(left)
        };
        let overrides = BarOverrides::default().with_options(list("clock"));
        let patterns = MonitorPatterns::new(vec!["DP-2".to_string()]);
        let rule = BarRule::new(patterns, None, overrides).unwrap();
        let bar = BarConfig::default()
            .with_size(BarSize::Pixels(BAR_HEIGHT))
            .with_options(list("calendar"))
            .with_rules(vec![rule]);
        let config = Config::default().with_bars(BarsConfig::new(vec![bar]));
        let mut read_model = AppReadModel::new(config, BTreeMap::new());
        read_model.name_to_ids = HashMap::from([
            (
                ModuleName::new("clock"),
                vec![ModuleId::new(1), ModuleId::new(2)],
            ),
            (ModuleName::new("calendar"), vec![ModuleId::new(3)]),
        ]);
        read_model.module_keys = keys_of_the_variants();
        read_model
    }

    /// The keys of the clock of the rule's variant (1), the plain clock (2) and the calendar (3).
    fn keys_of_the_variants() -> HashMap<ModuleId, ModuleKey> {
        let key = |id: u32, name: &str, variant: ContentVariant| {
            let key = ModuleKey::from_name(BarName::main(), ModuleName::new(name));
            (ModuleId::new(id), key.in_variant(variant))
        };
        HashMap::from([
            key(1, "clock", ContentVariant::new(vec![0])),
            key(2, "clock", ContentVariant::none()),
            key(3, "calendar", ContentVariant::none()),
        ])
    }

    #[test]
    fn an_output_lays_out_the_root_and_slots_of_its_variant_only() {
        let mut read_model = model_with_a_content_rule();
        let main = BarName::main();
        read_model.root_modules = BTreeMap::from([
            ((main.clone(), ContentVariant::none()), ModuleId::new(10)),
            ((main, ContentVariant::new(vec![0])), ModuleId::new(20)),
        ]);
        let ids_on = |output: &str| {
            let on_bar = MonitorBar::new(MonitorId::new(output), BarWidth::new(BAR_WIDTH));
            let bar = read_model.config().bars().running();
            let layouts = read_model.calculate_layout(&on_bar, bar);
            layouts.iter().map(ModuleLayout::id).collect::<Vec<_>>()
        };

        assert_eq!(ids_on("DP-1"), [ModuleId::new(10), ModuleId::new(3)]);
        assert_eq!(ids_on("DP-2"), [ModuleId::new(20), ModuleId::new(1)]);
    }

    #[test]
    fn a_slot_name_stands_only_for_the_instances_of_its_bar() {
        let mut read_model = model(&[("left", &["clock"])], &[Size::new(50, 10)]);
        let clock = ModuleName::new("clock");
        let side = BarName::new("side").unwrap();
        read_model
            .name_to_ids
            .insert(clock.clone(), vec![ModuleId::new(7), ModuleId::new(1)]);
        read_model.module_keys = HashMap::from([
            (ModuleId::new(7), ModuleKey::from_name(side, clock.clone())),
            (
                ModuleId::new(1),
                ModuleKey::from_name(BarName::main(), clock),
            ),
        ]);

        let layout_of = |bar: BarName| {
            let monitor_bar = MonitorBar::new(MonitorId::new("DP-1"), BarWidth::new(BAR_WIDTH));
            let monitor_bar = monitor_bar.named(bar);
            let layouts =
                read_model.calculate_layout(&monitor_bar, read_model.config().bars().running());
            layouts.iter().map(ModuleLayout::id).collect::<Vec<_>>()
        };

        assert_eq!(layout_of(BarName::main()), vec![ModuleId::new(1)]);
        assert_eq!(
            layout_of(BarName::new("side").unwrap()),
            vec![ModuleId::new(7)]
        );
    }

    #[test]
    fn the_computed_layouts_of_another_bar_are_not_laid_out_on_this_one() {
        let mut read_model = model(&[], &[]);
        let side = BarName::new("side").unwrap();
        let (own, other) = (ModuleId::new(1), ModuleId::new(2));
        read_model.module_keys = HashMap::from([
            (
                own,
                ModuleKey::from_name(BarName::main(), ModuleName::new("clock")),
            ),
            (other, ModuleKey::from_name(side, ModuleName::new("clock"))),
        ]);
        let bounds = ChildBounds::new(rect(0, 0, Size::new(10, 10)), SizeConstraint::none());
        read_model.computed_layouts.insert(
            MonitorId::new("DP-1"),
            HashMap::from([(own, bounds), (other, bounds)]),
        );

        let ids: Vec<ModuleId> = read_model
            .computed_layouts_on(&MonitorBar::new(
                MonitorId::new("DP-1"),
                BarWidth::new(BAR_WIDTH),
            ))
            .unwrap()
            .iter()
            .map(ModuleLayout::id)
            .collect();

        assert_eq!(ids, vec![own]);
    }
}
