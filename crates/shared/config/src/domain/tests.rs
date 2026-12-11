//! Unit tests for the config domain types.
use std::collections::HashMap;

use cranky_primitives::ModuleName;
use cranky_primitives::{ModuleOptions, PopupOffset};

use super::*;

#[test]
fn test_font_family() {
    let family = FontFamily::new("Inter".into());
    assert_eq!(family.as_str(), "Inter");
}

#[test]
fn test_font_size() {
    let size = FontSize::new(12.5);
    assert!((size.value() - 12.5).abs() < f32::EPSILON);
}

#[test]
fn test_margin_offset() {
    let offset = MarginOffset::new(15);
    assert_eq!(offset.value(), 15);
}

#[test]
fn test_margin_config() {
    let margin = MarginConfig::new(
        AxisMargins::new(MarginOffset::new(1), MarginOffset::new(2)),
        AxisMargins::new(MarginOffset::new(3), MarginOffset::new(4)),
    );
    assert_eq!(margin.top().value(), 1);
    assert_eq!(margin.bottom().value(), 2);
    assert_eq!(margin.left().value(), 3);
    assert_eq!(margin.right().value(), 4);
}

#[test]
fn test_partial_margin_overrides_each_side_it_sets() {
    let partial = PartialMarginConfig::new(
        AxisMargins::new(Some(MarginOffset::new(1)), Some(MarginOffset::new(2))),
        AxisMargins::new(None, Some(MarginOffset::new(4))),
    );
    assert_eq!(partial.top(), Some(MarginOffset::new(1)));
    assert_eq!(partial.bottom(), Some(MarginOffset::new(2)));
    assert_eq!(partial.left(), None);
    assert_eq!(partial.right(), Some(MarginOffset::new(4)));

    let base = MarginConfig::new(
        AxisMargins::new(MarginOffset::new(10), MarginOffset::new(20)),
        AxisMargins::new(MarginOffset::new(30), MarginOffset::new(40)),
    );
    let merged = base.with_partial_overrides(&partial);
    assert_eq!(
        [merged.top(), merged.bottom(), merged.left(), merged.right()].map(MarginOffset::value),
        [1, 2, 30, 4]
    );
}

#[test]
fn test_root_config_defaults() {
    let root = RootConfig::default();
    assert_eq!(root.name().as_str(), "bar");
    assert_eq!(root.height().value(), 30);
    assert_eq!(root.vertical_alignment(), VerticalAlignment::Center);
}

#[test]
fn test_modules_config() {
    let mut modules_map = HashMap::new();
    modules_map.insert(
        ModuleName::new("time"),
        ModuleConfig::new(ModuleName::new("time"), ModuleOptions::default()),
    );
    let modules = ModulesConfig::new(modules_map);

    let config = Config::default().with_modules(modules);
    assert!(config.modules().get(&ModuleName::new("time")).is_some());
    assert_eq!(
        config
            .modules()
            .get(&ModuleName::new("time"))
            .unwrap()
            .name(),
        "time"
    );
    assert_eq!(config.popup().behavior(), PopupBehavior::Global);
}

#[test]
fn test_popup_config() {
    let popup = PopupConfig::new(
        PopupBehavior::PerMonitor,
        cranky_primitives::PopupOffset::new(0, 8),
        PopupEmbed::Subsurface,
    );
    assert_eq!(popup.embed(), PopupEmbed::Subsurface);
    assert_eq!(popup.behavior(), PopupBehavior::PerMonitor);
    assert_eq!(popup.offset(), cranky_primitives::PopupOffset::new(0, 8));
    assert_eq!(PopupBehavior::default(), PopupBehavior::Global);
    assert_eq!(
        PopupConfig::default().offset(),
        cranky_primitives::PopupOffset::new(0, 8)
    );
}

#[test]
fn test_module_config_engine() {
    let explicit = EngineSelection::Explicit(EngineId::new("rhai"));
    let cfg =
        ModuleConfig::new("clock".into(), ModuleOptions::default()).with_engine(explicit.clone());
    assert_eq!(cfg.engine(), &explicit);
    assert_eq!(
        cfg.engine().as_explicit().map(EngineId::as_str),
        Some("rhai")
    );
    assert!(!cfg.engine().is_auto());
}

#[test]
fn test_module_config_starts_enabled_with_its_name_and_options() {
    let explicit = EngineSelection::Explicit(EngineId::new("rhai"));
    let cfg = ModuleConfig::new("clock".into(), ModuleOptions::default()).with_engine(explicit);
    assert_eq!(cfg.name(), "clock");
    assert!(cfg.is_enabled());
    assert!(cfg.options().is_empty());
}

#[test]
fn test_engine_selection_defaults_to_auto() {
    let auto = EngineSelection::default();
    assert!(auto.is_auto());
    assert_eq!(auto.as_explicit(), None);
}

fn solid(red: u8, green: u8, blue: u8) -> cranky_primitives::DrawingColor {
    cranky_primitives::DrawingColor::Solid(cranky_primitives::Color::rgb(red, green, blue))
}

#[test]
fn test_tooltip_config_builder() {
    let background = solid(10, 20, 30);
    let border_color = solid(40, 50, 60);
    let text_color = solid(70, 80, 90);

    let config = TooltipConfig::default()
        .with_background(background.clone())
        .with_border_color(border_color.clone())
        .with_text_color(text_color.clone());

    assert_eq!(config.background(), &background);
    assert_eq!(config.border_color(), &border_color);
    assert_eq!(config.text_color(), &text_color);
}

#[test]
fn test_tooltip_config_builder_sets_the_font_and_box() {
    let font = Some(FontFamily::new("Roboto".to_string()));
    let size = Some(FontSize::new(14.0));
    let radius = BorderRadius::new(6.0);
    let border_width = BorderSize::new(2.0);
    let padding = PaddingOffset::new(12);

    let config = TooltipConfig::default()
        .with_font(font.clone())
        .with_size(size)
        .with_radius(radius)
        .with_border_width(border_width)
        .with_padding(padding);

    assert_eq!(config.font(), font.as_ref());
    assert_eq!(config.size(), size);
    assert_eq!(config.radius(), radius);
    assert_eq!(config.border_width(), border_width);
    assert_eq!(config.padding(), padding);
}

#[test]
fn popup_embed_defaults_to_composite() {
    assert_eq!(PopupEmbed::default(), PopupEmbed::Composite);
    assert_eq!(PopupConfig::default().embed(), PopupEmbed::Composite);
}

#[test]
fn test_a_popup_override_replaces_only_the_offset_and_embed_it_sets() {
    let global = PopupConfig::new(
        PopupBehavior::PerModule,
        PopupOffset::new(1, 8),
        PopupEmbed::Composite,
    );

    let none = global.overridden_by(&PopupOverride::default());
    assert_eq!(none, global);

    let offset = global.overridden_by(&PopupOverride::new(Some(PopupOffset::new(3, 4)), None));
    assert_eq!(
        (offset.behavior(), offset.offset(), offset.embed()),
        (
            PopupBehavior::PerModule,
            PopupOffset::new(3, 4),
            PopupEmbed::Composite
        )
    );

    let embed = global.overridden_by(&PopupOverride::new(None, Some(PopupEmbed::Subsurface)));
    assert_eq!(
        (embed.offset(), embed.embed()),
        (PopupOffset::new(1, 8), PopupEmbed::Subsurface)
    );
}

/// Only an immediate mode with a limit paces steps, one per `1 / fps_limit`.
#[test]
fn only_an_immediate_mode_with_a_limit_has_a_step_interval() {
    use std::time::Duration;
    assert_eq!(
        RenderingMode::new_immediate(Some(50)).min_step_interval(),
        Some(Duration::from_millis(20))
    );
    assert_eq!(
        RenderingMode::new_immediate(Some(0)).min_step_interval(),
        None
    );
    assert_eq!(RenderingMode::new_immediate(None).min_step_interval(), None);
    assert_eq!(RenderingMode::new_timebased(100).min_step_interval(), None);
}
