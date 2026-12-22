//! Tests that `[bar.<name>]` tables and the `[root]` alias reach the domain bars, and that every
//! rule they break is reported.
use cranky_primitives::{DynamicValue, MonitorFocus, PopupOffset};
use cranky_test_utils::capture_logs;

use super::*;
use crate::domain::{
    BarAlign, BarConfigError, BarLayer, BarLength, BarName, BarSize, DismissTrigger, Edge,
    Exclusivity, KeyboardMode, MarginOffset, Paint, Visibility,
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
    assert_eq!(load("").unwrap().bars().running().height().value(), 30);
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
    assert_eq!(config.bars().running().height().value(), 30);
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
fn test_escape_needs_a_keyboard_mode() {
    let expected = [BarConfigError::EscapeNeedsKeyboard { bar: "main".into() }];

    assert_eq!(errors_of("[bar.main]\ndismiss = [\"escape\"]\n"), expected);
    assert_eq!(
        errors_of("[bar.main]\ndismiss = [\"escape\", \"click_outside\"]\n"),
        expected
    );
}

#[test]
fn test_click_outside_needs_no_keyboard() {
    let config = load("[bar.main]\ndismiss = [\"click_outside\"]\n").unwrap();

    assert_eq!(
        config.bars().running().validate(),
        Vec::<BarConfigError>::new()
    );
    assert_eq!(
        config.bars().running().dismiss(),
        [DismissTrigger::ClickOutside]
    );
}

#[test]
fn test_a_bar_that_lists_only_click_outside_keeps_keyboard_none() {
    let config = load("[bar.main]\ndismiss = [\"click_outside\"]\n").unwrap();
    let bar = config.bars().running();

    assert_eq!(bar.keyboard(), KeyboardMode::None);
    assert_eq!(bar.validate(), Vec::<BarConfigError>::new());
}

#[test]
fn test_click_other_bar_parses_alone_and_with_click_outside_and_needs_no_keyboard() {
    let alone = load("[bar.main]\ndismiss = [\"click_other_bar\"]\n").unwrap();
    let both = load("[bar.main]\ndismiss = [\"click_outside\", \"click_other_bar\"]\n").unwrap();

    assert_eq!(
        alone.bars().running().dismiss(),
        [DismissTrigger::ClickOtherBar]
    );
    assert_eq!(
        both.bars().running().dismiss(),
        [DismissTrigger::ClickOutside, DismissTrigger::ClickOtherBar]
    );
    for config in [&alone, &both] {
        let bar = config.bars().running();
        assert_eq!(bar.keyboard(), KeyboardMode::None);
        assert_eq!(bar.validate(), Vec::<BarConfigError>::new());
    }
}

#[test]
fn test_click_other_bar_does_not_stand_for_click_outside() {
    let config = load("[bar.main]\ndismiss = [\"click_other_bar\"]\n").unwrap();

    assert!(
        !config
            .bars()
            .running()
            .ever_dismisses_on(DismissTrigger::ClickOutside)
    );
}

#[test]
fn test_exclusive_with_click_other_bar_alone_still_needs_escape() {
    let errors =
        errors_of("[bar.main]\nkeyboard = \"exclusive\"\ndismiss = [\"click_other_bar\"]\n");

    assert_eq!(
        errors,
        [BarConfigError::ExclusiveNeedsEscape { bar: "main".into() }]
    );
}

#[test]
fn test_focus_lost_is_no_longer_a_dismiss_value() {
    let error = toml::from_str::<ConfigDto>("[bar.main]\ndismiss = [\"focus_lost\"]\n")
        .unwrap_err()
        .to_string();

    assert!(error.contains("focus_lost"), "{error}");
    assert!(error.contains("click_outside"), "{error}");
}

#[test]
fn test_exclusive_with_click_outside_alone_still_needs_escape() {
    let errors = errors_of("[bar.main]\nkeyboard = \"exclusive\"\ndismiss = [\"click_outside\"]\n");

    assert_eq!(
        errors,
        [BarConfigError::ExclusiveNeedsEscape { bar: "main".into() }]
    );
}

#[test]
fn test_ever_dismisses_on_looks_at_the_bar_and_at_its_rules() {
    let plain = default_bar();
    let listed = load("[bar.main]\ndismiss = [\"click_outside\"]\n").unwrap();
    let by_rule =
        load("[bar.main]\n[[bar.main.rule]]\nfocused = true\ndismiss = [\"click_outside\"]\n")
            .unwrap();
    let only_escape =
        load("[bar.main]\nkeyboard = \"on_demand\"\ndismiss = [\"escape\"]\n").unwrap();

    let ever = |bar: &crate::domain::BarConfig| bar.ever_dismisses_on(DismissTrigger::ClickOutside);
    assert!(!ever(&plain));
    assert!(ever(listed.bars().running()));
    assert!(ever(by_rule.bars().running()));
    assert!(!ever(only_escape.bars().running()));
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
fn test_the_running_bar_is_the_first_by_order_then_name() {
    let by_name =
        load("[bar.zeta]\nsize = 10\n[bar.main]\nsize = 50\n[bar.alpha]\nsize = 20\n").unwrap();
    assert_eq!(by_name.bars().running().height().value(), 20);
    assert_eq!(by_name.bars().iter().count(), 3);

    let by_order = load("[bar.alpha]\nsize = 20\n[bar.main]\nsize = 50\norder = -1\n").unwrap();
    assert_eq!(by_order.bars().running().height().value(), 50);
}

#[test]
fn test_the_running_bar_reads_the_module_options_and_margin_of_its_table() {
    let config = load(
        "[bar.main]\nmodule = \"custom\"\nmargin = 6\n[bar.main.options]\ncenter = [\"clock\"]\n",
    )
    .unwrap();

    let bar = config.bars().running();
    assert_eq!(bar.module().as_str(), "custom");
    assert_eq!(bar.margin().top(), MarginOffset::new(6));
    assert!(bar.options().get("center").is_some());
}

#[test]
fn test_a_root_table_is_an_error_naming_the_migrate_command() {
    let errors = errors_of("[root]\nheight = 40\n");

    assert_eq!(errors, [BarConfigError::RootRemoved]);
    assert!(errors[0].to_string().contains("cranky config migrate"));
}

#[test]
fn test_a_root_table_next_to_bar_tables_is_reported_with_the_other_errors() {
    let errors = errors_of("[root]\n[bar.side]\nsize = 0\n");

    assert!(errors.contains(&BarConfigError::RootRemoved), "{errors:?}");
    assert!(errors.len() > 1, "{errors:?}");
}

#[test]
fn test_a_root_table_with_a_valid_bar_is_still_an_error() {
    let errors = errors_of("[root]\n[bar.side]\n");

    assert_eq!(errors, [BarConfigError::RootRemoved]);
}

#[test]
fn test_no_key_of_a_bar_is_logged_as_having_no_effect() {
    let toml = "[bar.main]\nmonitors = [\"DP-1\"]\nvisible = false\nkeyboard = \"on_demand\"\n\
                dismiss = [\"escape\"]\n[bar.main.modules.clock]\nformat = \"x\"\n";
    let logs = capture_logs(|| {
        load(toml).unwrap();
    });

    assert!(!logs.contains("no effect"), "{logs}");
    assert!(!logs.contains("deprecated"), "{logs}");
}

#[test]
fn test_no_bar_is_logged_as_not_drawn() {
    let logs = capture_logs(|| {
        load("[bar.main]\n[bar.side]\nedge = \"left\"\n").unwrap();
    });

    assert!(!logs.contains("not drawn"), "{logs}");
}

#[test]
fn test_a_bar_popup_table_sets_only_what_it_names() {
    let config = load("[bar.main.popup]\nembed = \"subsurface\"\n").unwrap();
    let popup = config.bars().running().popup();
    assert_eq!(
        (popup.offset(), popup.paint()),
        (None, Some(Paint::Subsurface))
    );

    let none = default_bar();
    assert_eq!((none.popup().offset(), none.popup().paint()), (None, None));
}

#[test]
fn test_paint_in_a_bar_popup_table_means_what_embed_did() {
    let paint = load("[bar.main.popup]\npaint = \"subsurface\"\n").unwrap();
    let embed = load("[bar.main.popup]\nembed = \"subsurface\"\n").unwrap();

    assert_eq!(
        paint.bars().running().popup().paint(),
        Some(Paint::Subsurface)
    );
    assert_eq!(
        embed.bars().running().popup(),
        paint.bars().running().popup()
    );
}

#[test]
fn test_paint_and_embed_in_one_popup_table_is_an_error_naming_the_table() {
    let global = errors_of("[popup]\npaint = \"composite\"\nembed = \"composite\"\n");
    let bar = errors_of("[bar.side.popup]\npaint = \"composite\"\nembed = \"subsurface\"\n");
    let rule = errors_of(
        "[[bar.side.rule]]\nmonitors = [\"DP-1\"]\n\
         popup = { paint = \"composite\", embed = \"composite\" }\n",
    );

    let table = |name: &str| BarConfigError::PopupPaintAndEmbed { table: name.into() };
    assert_eq!(global, [table("[popup]")]);
    assert_eq!(bar, [table("the popup table of bar \"side\"")]);
    assert_eq!(rule, [table("the popup table of bar \"side\"")]);
    assert_eq!(
        global[0].to_string(),
        "[popup] sets both `paint` and `embed`: `embed` is deprecated, keep only `paint`"
    );
}

#[test]
fn test_a_popup_conflict_is_reported_with_the_errors_of_the_bars() {
    let errors =
        errors_of("[popup]\npaint = \"composite\"\nembed = \"composite\"\n[bar.main]\nsize = 0\n");

    assert!(errors.len() >= 2, "{errors:?}");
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

#[test]
fn test_a_bar_paints_composite_unless_it_says_subsurface() {
    assert_eq!(default_bar().paint(), Paint::Composite);
    let composite = load("[bar.main]\npaint = \"composite\"\n").unwrap();
    let subsurface = load("[bar.main]\npaint = \"subsurface\"\n").unwrap();

    assert_eq!(composite.bars().running().paint(), Paint::Composite);
    assert_eq!(subsurface.bars().running().paint(), Paint::Subsurface);
}

#[test]
fn test_an_unknown_paint_is_an_error_that_lists_both_values() {
    let error = toml::from_str::<ConfigDto>("[bar.main]\npaint = \"layered\"\n").unwrap_err();

    let message = error.to_string();
    assert!(message.contains("composite"), "{message}");
    assert!(message.contains("subsurface"), "{message}");
}

#[test]
fn test_the_paint_of_a_bar_and_the_embed_of_its_popup_are_independent() {
    let config = load(
        "[bar.main]\npaint = \"subsurface\"\n[popup]\nembed = \"composite\"\n\
         [bar.other]\n[bar.other.popup]\nembed = \"subsurface\"\n",
    )
    .unwrap();

    let main = config.bars().running();
    assert_eq!(main.paint(), Paint::Subsurface);
    assert_eq!(main.popup().paint(), None);
    assert_eq!(config.popup().paint(), Paint::Composite);
}
