//! How the read model lays out the bar's slots.

use cranky_config::domain::{BarConfig, BarOverrides, BarRule, BarSize, BarsConfig, Config};
use cranky_primitives::geometry::{BarWidth, Size};
use cranky_primitives::{
    DynamicValue, ModuleId, ModuleName, ModuleOptions, MonitorFocus, MonitorId,
};
use cranky_wayland::domain::AppReadModel;
use cranky_wayland::ports::MonitorBar;
use std::collections::HashMap;

/// Root options placing, in each slot, the modules named in it.
fn slots(entries: &[(&str, &[&str])]) -> ModuleOptions {
    let names = |names: &[&str]| {
        DynamicValue::Array(
            names
                .iter()
                .map(|name| DynamicValue::String((*name).to_string()))
                .collect(),
        )
    };
    ModuleOptions::new(
        entries
            .iter()
            .map(|(slot, slot_names)| ((*slot).to_string(), names(slot_names)))
            .collect(),
    )
}

/// A read model of `config` holding the modules `(name, id, size)`, sized on `DP-1`.
fn read_model_with(config: Config, modules: &[(&str, u32, Size)]) -> AppReadModel {
    let ids = modules.iter().map(|(_, id, _)| ModuleId::new(*id));
    let named = |(name, id, _): &(&str, u32, Size)| (ModuleName::new(*name), ModuleId::new(*id));
    let sizes = modules
        .iter()
        .map(|(_, id, size)| (ModuleId::new(*id), *size));
    let mut model = AppReadModel::new(config, std::collections::BTreeMap::new());
    model.set_module_ids(ids.collect());
    model.set_module_names(
        modules
            .iter()
            .map(named)
            .map(|(name, id)| (id, name))
            .collect(),
    );
    model.set_name_to_ids(
        modules
            .iter()
            .map(named)
            .map(|(name, id)| (name, vec![id]))
            .collect(),
    );
    model.set_module_sizes(HashMap::from([(MonitorId::new("DP-1"), sizes.collect())]));
    model
}

#[test]
fn test_calculate_layout_unfocused() {
    let overrides = BarOverrides::default().with_size(BarSize::Pixels(20));
    let rule = BarRule::new(None, Some(MonitorFocus::Unfocused), overrides).expect("a rule");
    let bar_config = BarConfig::default()
        .with_options(slots(&[("center", &["clock"])]))
        .with_rules(vec![rule]);
    let config = Config::default().with_bars(BarsConfig::new(vec![bar_config.clone()]));
    let read_model = read_model_with(config.clone(), &[("clock", 1, Size::new(50, 10))]);
    let bar = MonitorBar::new(MonitorId::new("DP-1"), BarWidth::new(1920));

    // 1. Calculate with focused config
    let layouts_focused = read_model.calculate_layout(&bar, config.bars().running());
    assert_eq!(layouts_focused.len(), 1);
    // height 30, available height = 30, module height = 10, y should be (30 - 10) / 2 = 10
    assert_eq!(layouts_focused[0].bounds().position().y(), 10);

    // 2. Calculate with the config the unfocused rule gives the bar
    let unfocused = bar_config.resolve("DP-1", MonitorFocus::Unfocused);
    let layouts_unfocused = read_model.calculate_layout(&bar, unfocused.bar());
    assert_eq!(layouts_unfocused.len(), 1);
    // height 20, available height = 20, module height = 10, y should be (20 - 10) / 2 = 5
    assert_eq!(layouts_unfocused[0].bounds().position().y(), 5);
}

#[test]
fn test_calculate_layout_left_right() {
    let options = slots(&[("left", &["m1", "m2"]), ("right", &["m3"])]);
    let bar_config = BarConfig::default().with_options(options);
    let config = Config::default().with_bars(BarsConfig::new(vec![bar_config]));
    let read_model = read_model_with(
        config.clone(),
        &[
            ("m1", 1, Size::new(100, 20)),
            ("m2", 2, Size::new(50, 20)),
            ("m3", 3, Size::new(80, 20)),
        ],
    );

    let bar = MonitorBar::new(MonitorId::new("DP-1"), BarWidth::new(1920));
    let layouts = read_model.calculate_layout(&bar, config.bars().running());
    assert_eq!(layouts.len(), 3);

    let gap = 8;
    let padding_h = 8;
    let x_of = |id: u32| {
        let layout = layouts
            .iter()
            .find(|layout| layout.id() == ModuleId::new(id));
        layout.unwrap().bounds().x()
    };
    assert_eq!(x_of(1), padding_h);
    assert_eq!(x_of(2), padding_h + 100 + gap);
    assert_eq!(x_of(3), 1920 - padding_h - 80);
}
