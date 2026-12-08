//! Tests that `[bar.<name>]` tables and the `[root]` alias reach the domain bars, and that every
//! rule they break is reported.
use cranky_primitives::{DynamicValue, MonitorFocus, PopupOffset};
use cranky_test_utils::capture_logs;

use super::*;
use crate::domain::{
    BarAlign, BarConfigError, BarLayer, BarLength, BarName, BarSize, DismissTrigger, Edge,
    Exclusivity, KeyboardMode, MarginOffset, PopupEmbed, Visibility,
};

struct AnyFamily;

impl crate::ports::FontValidatorPort for AnyFamily {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

fn parse(toml_str: &str) -> ConfigDto {
    toml::from_str(toml_str).unwrap_or_else(|error| panic!("{error}"))
}

fn load(toml_str: &str) -> Result<crate::domain::Config, Vec<BarConfigError>> {
    parse(toml_str).into_domain(&AnyFamily)
}

fn errors_of(toml_str: &str) -> Vec<BarConfigError> {
    load(toml_str).unwrap_err()
}

fn bar_name(name: &str) -> BarName {
    BarName::new(name).unwrap_or_else(|error| panic!("{error}"))
}

fn default_bar() -> crate::domain::BarConfig {
    let config = load("").unwrap_or_else(|errors| panic!("{errors:?}"));
    config.bars().running().clone()
}

#[test]
fn test_a_config_with_neither_table_has_the_default_bar_main() {
    let bar = default_bar();

    assert_eq!(bar.name().as_str(), "main");
    assert_eq!(bar.module().as_str(), "bar");
    assert_eq!(bar.size(), BarSize::Pixels(30));
    assert_eq!(load("").unwrap().root().height().value(), 30);
}

#[test]
fn test_the_default_bar_sits_on_top_fills_its_edge_and_reserves_its_space() {
    let bar = default_bar();

    assert_eq!(
        (bar.edge(), bar.length(), bar.align()),
        (Edge::Top, BarLength::Fill, BarAlign::Center)
    );
    assert_eq!(
        (bar.layer(), bar.order(), bar.exclusive(), bar.visible()),
        (BarLayer::Top, 0, Exclusivity::Reserved, Visibility::Shown)
    );
}

#[test]
fn test_the_default_bar_takes_no_keyboard_and_matches_every_monitor() {
    let bar = default_bar();

    assert_eq!(bar.keyboard(), KeyboardMode::None);
    assert_eq!(bar.dismiss(), []);
    assert_eq!(bar.monitors(), None);
}

const DRAWER: &str = r#"
    [bar.drawer]
    module = "panel"
    edge = "right"
    size = 320
    length = "60%"
    align = "end"
    margin = { top = 1, bottom = 2, left = 3, right = 4 }
    layer = "overlay"
    order = -2
    exclusive = false
    visible = false
    keyboard = "on_demand"
    dismiss = ["escape"]
    monitors = ["DP-*", "!DP-3"]

    [bar.drawer.options]
    left = ["clock"]

    [bar.drawer.modules.clock]
    format = "%H"

    [bar.drawer.popup]
    offset = { x = 0, y = 4 }

    [bar.drawer.animation]
    kind = "slide"

    [[bar.drawer.rule]]
    focused = true
"#;

#[test]
fn test_every_placement_key_of_a_bar_reaches_its_getter() {
    let config = load(DRAWER).unwrap();

    let bar = config.bars().get(&bar_name("drawer")).unwrap();
    assert_eq!(
        (
            bar.module().as_str(),
            bar.edge(),
            bar.size(),
            bar.length(),
            bar.align()
        ),
        (
            "panel",
            Edge::Right,
            BarSize::Pixels(320),
            BarLength::Percent(60.0),
            BarAlign::End
        )
    );
    assert_eq!(
        (bar.layer(), bar.order(), bar.exclusive(), bar.visible()),
        (BarLayer::Overlay, -2, Exclusivity::Free, Visibility::Hidden)
    );
    assert_eq!(bar.margin().left(), MarginOffset::new(3));
}

#[test]
fn test_the_keyboard_and_monitor_keys_of_a_bar_reach_their_getters() {
    let config = load(DRAWER).unwrap();

    let bar = config.bars().get(&bar_name("drawer")).unwrap();
    assert_eq!(bar.keyboard(), KeyboardMode::OnDemand);
    assert_eq!(bar.dismiss(), [DismissTrigger::Escape]);
    assert_eq!(bar.monitors().unwrap().as_slice(), ["DP-*", "!DP-3"]);
}

#[test]
fn test_the_sub_tables_of_a_bar_reach_their_getters() {
    let config = load(DRAWER).unwrap();

    let bar = config.bars().get(&bar_name("drawer")).unwrap();
    let clock = bar
        .module_options("clock")
        .and_then(|options| options.get("format"));
    assert_eq!(clock, Some(&DynamicValue::String("%H".into())));
    assert!(bar.options().get("left").is_some());
    assert_eq!(bar.popup().offset(), Some(PopupOffset::new(0, 4)));
    assert_eq!(
        bar.animation().get("kind"),
        Some(&DynamicValue::String("slide".into()))
    );
    assert_eq!(bar.rules().len(), 1);
    assert_eq!(bar.rules()[0].focused(), Some(MonitorFocus::Focused));
}

#[test]
fn test_an_unknown_key_in_a_bar_table_is_an_error_not_an_option() {
    let error = toml::from_str::<ConfigDto>("[bar.main]\nleft = [\"clock\"]\n").unwrap_err();

    assert!(
        error.to_string().contains("unknown field `left`"),
        "{error}"
    );
}

#[test]
fn test_an_unknown_value_for_an_enumerated_key_is_an_error() {
    for key in [
        "edge = \"middle\"",
        "layer = \"above\"",
        "align = \"left\"",
        "keyboard = \"always\"",
    ] {
        let source = format!("[bar.main]\n{key}\n");
        assert!(toml::from_str::<ConfigDto>(&source).is_err(), "{key}");
    }
}

#[test]
fn test_size_auto_is_accepted_and_the_running_bar_keeps_30_pixels() {
    let config = load("[bar.main]\nsize = \"auto\"\n").unwrap();

    assert_eq!(config.bars().running().size(), BarSize::Auto);
    assert_eq!(config.root().height().value(), 30);
}

#[test]
fn test_a_size_or_length_below_one_pixel_is_an_error() {
    for source in ["size = 0", "size = -4", "length = 0"] {
        let errors = errors_of(&format!("[bar.main]\n{source}\n"));
        let key = source.split(' ').next().unwrap();
        assert!(
            matches!(errors.as_slice(), [BarConfigError::BelowOnePixel { key: found, .. }] if *found == key),
            "{source}: {errors:?}"
        );
    }
}

#[test]
fn test_a_size_or_length_of_the_wrong_kind_is_an_error() {
    let errors = errors_of("[bar.main]\nsize = \"huge\"\nlength = \"long\"\n");

    assert!(matches!(
        errors.as_slice(),
        [
            BarConfigError::InvalidSize { .. },
            BarConfigError::InvalidLength { .. }
        ]
    ));
}

#[test]
fn test_a_percentage_length_is_accepted_from_one_to_one_hundred_fractions_included() {
    for (text, expected) in [("1%", 1.0), ("33.5%", 33.5), ("100%", 100.0)] {
        let config = load(&format!("[bar.main]\nlength = \"{text}\"\n")).unwrap();
        assert_eq!(
            config.bars().running().length(),
            BarLength::Percent(expected)
        );
    }
}

#[test]
fn test_a_percentage_length_outside_one_to_one_hundred_is_an_error() {
    for text in ["0%", "0.5%", "101%"] {
        let errors = errors_of(&format!("[bar.main]\nlength = \"{text}\"\n"));
        assert!(
            matches!(
                errors.as_slice(),
                [BarConfigError::PercentOutOfRange { .. }]
            ),
            "{text}: {errors:?}"
        );
    }
}

#[test]
fn test_a_percentage_without_a_percent_sign_is_an_error() {
    let errors = errors_of("[bar.main]\nlength = \"60\"\n");

    assert!(matches!(
        errors.as_slice(),
        [BarConfigError::InvalidLength { .. }]
    ));
}

#[test]
fn test_empty_monitors_is_an_error_and_unset_is_not() {
    assert_eq!(
        errors_of("[bar.main]\nmonitors = []\n"),
        [BarConfigError::EmptyMonitors { bar: "main".into() }]
    );
    assert!(
        load("[bar.main]\n")
            .unwrap()
            .bars()
            .running()
            .monitors()
            .is_none()
    );
}

#[test]
fn test_dismiss_with_no_keyboard_is_an_error() {
    let errors = errors_of("[bar.main]\ndismiss = [\"escape\"]\n");

    assert_eq!(
        errors,
        [BarConfigError::DismissNeedsKeyboard { bar: "main".into() }]
    );
}

#[test]
fn test_focus_lost_is_not_supported_yet_with_any_keyboard_mode() {
    for keyboard in ["on_demand", "exclusive"] {
        let errors = errors_of(&format!(
            "[bar.main]\nkeyboard = \"{keyboard}\"\ndismiss = [\"escape\", \"focus_lost\"]\n"
        ));
        assert_eq!(
            errors,
            [BarConfigError::FocusLostNotSupported { bar: "main".into() }]
        );
    }
    let message = BarConfigError::FocusLostNotSupported { bar: "main".into() }.to_string();
    assert!(message.contains("#256"), "{message}");
}

#[test]
fn test_an_exclusive_keyboard_needs_escape_as_a_way_out() {
    let errors = errors_of("[bar.main]\nkeyboard = \"exclusive\"\n");
    assert_eq!(
        errors,
        [BarConfigError::ExclusiveNeedsEscape { bar: "main".into() }]
    );

    assert!(load("[bar.main]\nkeyboard = \"exclusive\"\ndismiss = [\"escape\"]\n").is_ok());
}

#[test]
fn test_every_broken_rule_of_every_bar_is_reported_together() {
    let errors = errors_of(
        "[bar.one]\nsize = 0\nmonitors = []\n[bar.two]\nkeyboard = \"exclusive\"\n[bar.\"bad name\"]\n",
    );

    assert_eq!(errors.len(), 4, "{errors:?}");
    assert!(errors.contains(&BarConfigError::ExclusiveNeedsEscape { bar: "two".into() }));
    assert!(errors.contains(&BarConfigError::InvalidName {
        name: "bad name".into()
    }));
}

#[test]
fn test_a_bar_name_is_one_to_thirty_two_characters_starting_with_a_letter_or_digit() {
    let long = "a".repeat(32);
    for name in ["main", "a", "9lives", "side_bar-2", long.as_str()] {
        assert!(BarName::new(name).is_ok(), "{name}");
    }
    for name in ["", "_x", "-x", "a b", "a.b", "é", &"a".repeat(33)] {
        assert_eq!(
            errors_of(&format!("[bar.\"{name}\"]\n")),
            vec![BarConfigError::InvalidName { name: name.into() }],
            "{name}"
        );
    }
}

#[test]
fn test_root_together_with_a_bar_table_is_an_error() {
    let errors = errors_of("[root]\nheight = 40\n[bar.side]\n");

    assert_eq!(errors, [BarConfigError::RootWithBars]);
}

const OLD_ROOT: &str = r#"
    [root]
    name = "topbar"
    height = 42
    vertical_alignment = "bottom"
    margin = { top = 1, bottom = 2, left = 3, right = 4 }
    left = ["clock"]

    [root.unfocused]
    height = 24
"#;

#[test]
fn test_root_alone_loads_as_the_bar_main_with_every_key_mapped() {
    let config = load(OLD_ROOT).unwrap();

    let bar = config.bars().running();
    assert_eq!(
        (
            bar.name().as_str(),
            bar.module().as_str(),
            bar.size(),
            bar.edge()
        ),
        ("main", "topbar", BarSize::Pixels(42), Edge::Top)
    );
    assert_eq!(bar.margin().bottom(), MarginOffset::new(2));
    assert!(bar.options().get("left").is_some());
    assert_eq!(config.bars().iter().count(), 1);
}

#[test]
fn test_root_alone_keeps_the_running_bar_exactly_as_before() {
    let config = load(OLD_ROOT).unwrap();

    let root = config.root();
    assert_eq!(
        (root.name().as_str(), root.height().value()),
        ("topbar", 42)
    );
    assert_eq!(
        root.vertical_alignment(),
        crate::domain::VerticalAlignment::Bottom
    );
    let unfocused = config
        .bars()
        .running()
        .resolve("DP-1", MonitorFocus::Unfocused);
    assert_eq!(unfocused.bar().as_root().height().value(), 24);
}

#[test]
fn test_the_running_bar_is_the_first_by_order_then_name() {
    let by_name =
        load("[bar.zeta]\nsize = 10\n[bar.main]\nsize = 50\n[bar.alpha]\nsize = 20\n").unwrap();
    assert_eq!(by_name.root().height().value(), 20);
    assert_eq!(by_name.bars().iter().count(), 3);

    let by_order = load("[bar.alpha]\nsize = 20\n[bar.main]\nsize = 50\norder = -1\n").unwrap();
    assert_eq!(by_order.root().height().value(), 50);
}

#[test]
fn test_the_running_bar_reads_the_module_options_and_margin_of_its_table() {
    let config = load(
        "[bar.main]\nmodule = \"custom\"\nmargin = 6\n[bar.main.options]\ncenter = [\"clock\"]\n",
    )
    .unwrap();

    let root = config.root();
    assert_eq!(root.name().as_str(), "custom");
    assert_eq!(root.margin().top(), MarginOffset::new(6));
    assert!(root.options().get("center").is_some());
}

#[test]
fn test_root_logs_one_deprecation_naming_the_migrate_command() {
    let logs = capture_logs(|| {
        load("[root]\nheight = 40\n").unwrap();
    });

    assert_eq!(logs.matches("[root] is deprecated").count(), 1, "{logs}");
    assert!(logs.contains("cranky config migrate"));
}

#[test]
fn test_bars_do_not_log_a_deprecation_and_log_only_the_keys_a_file_sets() {
    let logs = capture_logs(|| {
        load("[bar.main]\nsize = 40\nedge = \"left\"\nkeyboard = \"on_demand\"\nvisible = false\n")
            .unwrap();
    });

    assert!(!logs.contains("deprecated"), "{logs}");
    assert!(logs.contains("visible, keyboard"), "{logs}");
    assert!(!logs.contains("size"), "{logs}");
    assert!(!logs.contains("edge"), "{logs}");
}

#[test]
fn test_a_bar_that_is_not_the_running_one_is_logged_as_not_drawn() {
    let logs = capture_logs(|| {
        load("[bar.main]\n[bar.side]\n").unwrap();
    });

    assert!(
        logs.contains("bar \"side\" is parsed but not drawn yet"),
        "{logs}"
    );
    assert!(!logs.contains("bar \"main\" sets"), "{logs}");
}

#[test]
fn test_a_config_that_sets_no_ignored_key_logs_nothing_about_bars() {
    let logs = capture_logs(|| {
        load("[bar.main]\nsize = 40\n").unwrap();
    });

    assert!(!logs.contains("no effect"), "{logs}");
}

#[test]
fn test_a_bar_popup_table_sets_only_what_it_names() {
    let config = load("[bar.main.popup]\nembed = \"subsurface\"\n").unwrap();
    let popup = config.bars().running().popup();
    assert_eq!(
        (popup.offset(), popup.embed()),
        (None, Some(PopupEmbed::Subsurface))
    );

    let none = default_bar();
    assert_eq!((none.popup().offset(), none.popup().embed()), (None, None));
}

#[test]
fn test_behavior_under_a_bar_popup_table_is_an_error_naming_the_bar() {
    let errors = errors_of("[bar.side.popup]\nbehavior = \"per_module\"\n");

    assert_eq!(
        errors,
        [BarConfigError::PopupBehaviorOverridden { bar: "side".into() }]
    );
    assert_eq!(
        errors[0].to_string(),
        "bar \"side\": popup.behavior is global and cannot be set per bar"
    );
}

#[test]
fn test_an_unknown_or_ill_typed_key_in_a_bar_popup_table_is_an_error() {
    for table in ["margin = 4", "embed = \"floating\"", "offset = \"far\""] {
        let errors = errors_of(&format!("[bar.main.popup]\n{table}\n"));
        assert!(
            matches!(errors.as_slice(), [BarConfigError::InvalidPopup { bar, .. }] if bar == "main"),
            "{table}: {errors:?}"
        );
    }
}

#[test]
fn test_a_bar_popup_table_logs_no_ignored_key() {
    let logs = capture_logs(|| {
        let _ = load("[bar.main.popup]\noffset = [0, 2]\n");
    });
    assert!(!logs.contains("no effect"), "{logs}");
}

#[test]
fn test_a_rules_popup_table_is_typed_like_the_bars_and_refuses_behavior() {
    let loaded =
        load("[[bar.main.rule]]\nfocused = false\n[bar.main.rule.popup]\noffset = [0, 2]\n");
    assert!(loaded.is_ok(), "{loaded:?}");

    let errors = errors_of(
        "[[bar.main.rule]]\nfocused = false\n[bar.main.rule.popup]\nbehavior = \"global\"\n",
    );
    assert!(
        errors.contains(&BarConfigError::PopupBehaviorOverridden { bar: "main".into() }),
        "{errors:?}"
    );
}
