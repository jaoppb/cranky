//! Tests of `[surface.<name>]`: its keys and defaults, that the `[bar.<name>]` it replaces
//! resolves to the same surface, and every rule it can break.
use cranky_primitives::{MonitorFocus, Orientation};

use super::*;
use crate::domain::{
    Anchor, BarConfig, BarConfigError, BarName, DismissTrigger, Edge, Exclusivity, Extent, Extents,
    InputMode, Placement,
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

fn surface(toml_str: &str) -> BarConfig {
    let config = load(toml_str).unwrap_or_else(|errors| panic!("{errors:?}"));
    config.bars().running().clone()
}

fn messages(toml_str: &str) -> Vec<String> {
    let errors = load(toml_str).unwrap_err();
    errors.iter().map(ToString::to_string).collect()
}

fn extents_of(keys: &str) -> Extents {
    surface(&format!("[surface.a]\n{keys}"))
        .placement()
        .extents()
}

#[test]
fn an_empty_surface_is_a_filled_top_strip_that_reserves_nothing() {
    let main = surface("[surface.main]\n");
    let expected = Placement::new(Anchor::Top, Extents::new(Extent::Fill, Extent::Pixels(30)));

    assert_eq!(main.placement(), &expected);
    assert_eq!(main.module().as_str(), "bar");
    assert_eq!(main.exclusive(), Exclusivity::Free);
}

#[test]
fn a_side_anchor_defaults_to_a_filled_side_strip() {
    for anchor in ["left", "right"] {
        let keys = format!("anchor = \"{anchor}\"\n");
        let expected = Extents::new(Extent::Pixels(30), Extent::Fill);
        assert_eq!(extents_of(&keys), expected, "{anchor}");
    }
}

#[test]
fn every_anchor_is_read() {
    let anchors = [
        ("top_left", Anchor::TopLeft),
        ("top", Anchor::Top),
        ("top_right", Anchor::TopRight),
        ("left", Anchor::Left),
        ("center", Anchor::Center),
        ("right", Anchor::Right),
        ("bottom_left", Anchor::BottomLeft),
        ("bottom", Anchor::Bottom),
        ("bottom_right", Anchor::BottomRight),
    ];
    for (written, anchor) in anchors {
        let read = surface(&format!("[surface.a]\nanchor = \"{written}\"\n"));
        assert_eq!(read.placement().anchor(), anchor, "{written}");
    }
}

#[test]
fn each_axis_takes_pixels_fill_a_share_and_auto() {
    let written = [
        ("360", Extent::Pixels(360)),
        ("\"fill\"", Extent::Fill),
        ("\"60%\"", Extent::Percent(60.0)),
        ("\"auto\"", Extent::Auto),
    ];
    for (value, extent) in written {
        let width = extents_of(&format!("width = {value}\nheight = 9\n"));
        assert_eq!(width, Extents::new(extent, Extent::Pixels(9)), "{value}");
        let height = extents_of(&format!("width = 9\nheight = {value}\n"));
        assert_eq!(height, Extents::new(Extent::Pixels(9), extent), "{value}");
    }
}

#[test]
fn a_wrong_size_names_the_surface_and_the_key() {
    assert_eq!(
        messages("[surface.a]\nwidth = \"wide\"\nheight = 0\n"),
        [
            "surface \"a\": width must be \"fill\", \"auto\", a number of pixels or a \
             percentage, not \"wide\"",
            "surface \"a\": height must be at least 1 pixel",
        ]
    );
    assert_eq!(
        messages("[surface.a]\nwidth = \"101%\"\n"),
        ["surface \"a\": a percentage width must be between 1% and 100%, not 101%"]
    );
}

#[test]
fn auto_on_both_axes_is_an_error() {
    assert_eq!(
        messages("[surface.a]\nwidth = \"auto\"\nheight = \"auto\"\n"),
        ["surface \"a\": width and height cannot both be \"auto\""]
    );
}

#[test]
fn a_surface_at_the_centre_cannot_reserve_space() {
    let expected =
        ["surface \"a\": exclusive = true needs an edge, and anchor = \"center\" touches none"];
    let keys = "[surface.a]\nanchor = \"center\"\nwidth = 9\nheight = 9\n";

    assert_eq!(messages(&format!("{keys}exclusive = true\n")), expected);
    assert_eq!(surface(keys).exclusive(), Exclusivity::Free);
}

#[test]
fn a_filled_thickness_cannot_be_reserved() {
    assert_eq!(
        messages("[surface.a]\nwidth = \"fill\"\nheight = \"fill\"\nexclusive = true\n"),
        ["surface \"a\": exclusive = true cannot reserve a \"fill\" thickness"]
    );
}

#[test]
fn a_rule_that_centres_an_exclusive_surface_is_refused() {
    let found = messages(
        "[surface.a]\nexclusive = true\n[[surface.a.rule]]\nfocused = true\nanchor = \"center\"\n",
    );

    assert!(
        found[0].starts_with("surface \"a\": rule 1 on its own is invalid"),
        "{found:?}"
    );
}

#[test]
fn the_edge_key_is_only_for_the_two_edges_of_a_corner() {
    let corner = "[surface.a]\nanchor = \"top_left\"\nwidth = 600\nheight = 40\n";

    assert_eq!(surface(corner).edge(), Edge::Top);
    assert_eq!(
        surface(&format!("{corner}edge = \"left\"\n")).edge(),
        Edge::Left
    );
    for keys in [
        format!("{corner}edge = \"right\"\n"),
        "[surface.a]\nedge = \"top\"\n".to_string(),
    ] {
        assert_eq!(
            messages(&keys),
            ["surface \"a\": edge must name one of the two edges of a corner anchor"]
        );
    }
}

#[test]
fn a_key_of_the_other_table_is_refused_by_name() {
    assert_eq!(
        messages("[surface.a]\nsize = 30\n"),
        ["surface \"a\": size is a key of [bar.<name>]"]
    );
    assert_eq!(
        messages("[bar.a]\nanchor = \"top\"\n"),
        ["bar \"a\": anchor is a key of [surface.<name>]"]
    );
    assert_eq!(
        messages("[surface.a]\n[[surface.a.rule]]\nfocused = true\nlength = 9\n"),
        ["surface \"a\": length is a key of [bar.<name>]"]
    );
}

#[test]
fn one_name_in_both_tables_is_an_error() {
    assert_eq!(
        messages("[surface.a]\n[bar.a]\n"),
        ["[bar.a] and [surface.a] have the same name: keep one"]
    );
}

#[test]
fn surfaces_and_bars_share_the_list_and_only_bars_are_deprecated() {
    let config = load("[surface.b]\n[bar.c]\n[bar.a]\n").unwrap();
    let names: Vec<&str> = config
        .bars()
        .iter()
        .map(|bar| bar.name().as_str())
        .collect();
    let deprecated: Vec<&str> = config
        .bars()
        .deprecated()
        .iter()
        .map(BarName::as_str)
        .collect();

    assert_eq!(names, ["a", "b", "c"]);
    assert_eq!(deprecated, ["a", "c"]);
}

#[test]
fn an_invalid_surface_name_says_surface() {
    assert!(messages("[surface.\"-a\"]\n")[0].starts_with("surface name \"-a\""));
}

#[test]
fn both_dismiss_spellings_are_read() {
    for written in ["click_other_surface", "click_other_bar"] {
        let read = surface(&format!("[surface.a]\ndismiss = [\"{written}\"]\n"));
        assert_eq!(read.dismiss(), [DismissTrigger::ClickOtherBar], "{written}");
    }
}

#[test]
fn a_surface_rule_moves_only_what_it_states() {
    let read = surface(
        "[surface.a]\nanchor = \"top_right\"\nwidth = 360\nheight = 40\n\
         [[surface.a.rule]]\nfocused = false\nheight = 600\n",
    );
    let placed = read.resolve("DP-1", MonitorFocus::Unfocused).bar().clone();

    assert_eq!(placed.placement().anchor(), Anchor::TopRight);
    assert_eq!(
        placed.placement().extents(),
        Extents::new(Extent::Pixels(360), Extent::Pixels(600))
    );
    assert_eq!(placed.placement().orientation(), Orientation::Vertical);
}

/// Each `[bar.a]` beside the `[surface.a]` that `config migrate` would write for it.
const MIGRATED: [(&str, &str); 7] = [
    (
        "",
        "anchor = \"top\"\nwidth = \"fill\"\nheight = 30\nexclusive = true\n",
    ),
    (
        "edge = \"left\"\nsize = 40\n",
        "anchor = \"left\"\nwidth = 40\nheight = \"fill\"\nexclusive = true\n",
    ),
    (
        "length = 600\nalign = \"end\"\n",
        "anchor = \"top_right\"\nwidth = 600\nheight = 30\nexclusive = true\n",
    ),
    (
        "edge = \"left\"\nlength = \"60%\"\nalign = \"start\"\n",
        "anchor = \"top_left\"\nwidth = 30\nheight = \"60%\"\nexclusive = true\n",
    ),
    (
        "edge = \"bottom\"\nsize = \"auto\"\nlength = 500\nexclusive = false\n",
        "anchor = \"bottom\"\nwidth = 500\nheight = \"auto\"\n",
    ),
    (
        "size = 90\nlength = 50\nalign = \"start\"\ndismiss = [\"click_other_bar\"]\n",
        "anchor = \"top_left\"\nwidth = 50\nheight = 90\nedge = \"top\"\nexclusive = true\n\
         dismiss = [\"click_other_surface\"]\n",
    ),
    ("align = \"end\"\n", "exclusive = true\n"),
];

#[test]
fn a_bar_and_its_migrated_surface_resolve_to_the_same_value() {
    for (bar, migrated) in MIGRATED {
        let old = surface(&format!("[bar.a]\n{bar}"));
        let new = surface(&format!("[surface.a]\n{migrated}"));
        let comparable = |config: &BarConfig| {
            let placed = config.placement();
            let keys = (placed.anchor(), placed.extents(), placed.touching_edge());
            (keys, config.exclusive(), config.dismiss().to_vec())
        };
        assert_eq!(comparable(&old), comparable(&new), "{bar}");
        assert_eq!(old.name(), &BarName::new("a").unwrap());
    }
}

/// A bar's rule that only shortens a filled bar still places it where its `align` says.
#[test]
fn a_bar_rule_keeps_the_align_of_a_filled_bar() {
    let bar = surface("[bar.a]\nalign = \"end\"\n[[bar.a.rule]]\nfocused = false\nlength = 600\n");
    let placed = bar.resolve("DP-1", MonitorFocus::Unfocused).bar().clone();

    assert_eq!(placed.placement().anchor(), Anchor::TopRight);
}

#[test]
fn input_is_the_whole_surface_unless_it_says_otherwise() {
    for (keys, input) in [
        ("", InputMode::Surface),
        ("input = \"surface\"\n", InputMode::Surface),
        ("input = \"drawn\"\n", InputMode::Drawn),
        ("input = \"none\"\n", InputMode::None),
    ] {
        let read = surface(&format!("[surface.a]\n{keys}"));
        assert_eq!(read.input(), input, "{keys}");
    }
}

#[test]
fn a_rule_changes_the_input_of_its_monitor_only() {
    let read = surface(
        "[surface.a]\ninput = \"drawn\"\n[[surface.a.rule]]\nmonitors = [\"DP-1\"]\ninput = \"none\"\n",
    );
    let input_on = |output| {
        let resolved = read.resolve(output, MonitorFocus::Unfocused);
        resolved.bar().input()
    };

    assert_eq!(input_on("DP-1"), InputMode::None);
    assert_eq!(input_on("DP-2"), InputMode::Drawn);
}

#[test]
fn a_bar_table_and_its_rules_have_no_input() {
    let found = messages(
        "[bar.a]\ninput = \"drawn\"\n[[bar.a.rule]]\nmonitors = [\"DP-1\"]\ninput = \"none\"\n",
    );

    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found
            .iter()
            .all(|message| message.contains("input is a key of [surface.<name>]")),
        "{found:?}"
    );
}

#[test]
fn an_unknown_input_is_refused() {
    let found = toml::from_str::<ConfigDto>("[surface.a]\ninput = \"painted\"\n");

    assert!(found.is_err());
}
