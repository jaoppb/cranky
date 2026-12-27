//! `[bar.<name>]` into `[surface.<name>]`: each row of the table of #623, the rules, the old
//! names, and the proof that both files resolve to the same surfaces on every monitor.

use super::*;
use cranky_config::domain::{Anchor, BarConfig, Config, Edge, Extent, Extents, Placement};
use cranky_primitives::{MonitorFocus, Orientation};

/// What `config migrate` prints for `text`.
fn migrated(text: &str) -> String {
    let home = TestHome::new("migrate-surfaces");
    let path = written(&home, "config.toml", text);
    migrate(&path, &[]).unwrap().stdout().to_owned()
}

fn loaded(text: &str) -> Config {
    let dto: cranky_config::adapters::dto::ConfigDto = toml::from_str(text).unwrap();
    dto.into_domain(&verify_font()).unwrap()
}

/// Where a surface is: its edge, the way it runs, its size and its anchor along an unfilled axis.
type Where = (Option<Edge>, Orientation, Extents, Option<Anchor>);

/// `bar` as `output` with `focus` shows it, content included: where it is, and the rest of it
/// without its rules.
fn shown(bar: &BarConfig, output: &str, focus: MonitorFocus) -> (Where, BarConfig) {
    let resolved = bar.resolve(output, focus);
    assert_eq!(resolved.skipped(), <&[usize]>::default(), "{output}");
    let content = resolved
        .applied()
        .iter()
        .filter_map(|index| bar.rules().get(*index))
        .fold(resolved.bar().clone(), |shown, rule| {
            rule.overrides().apply_content(shown)
        });
    let placement = content.placement();
    let orientation = placement.orientation();
    let extents = placement.extents();
    let filled = extents.along(orientation) == Extent::Fill;
    let anchor = (!filled).then(|| placement.anchor());
    let place = (placement.touching_edge(), orientation, extents, anchor);
    let rest = content
        .with_placement(Placement::default())
        .with_rules(Vec::new());
    (place, rest)
}

/// Asserts that both files give every surface the same on each of `outputs`, focused and not.
fn same_on_every_monitor(before: &str, after: &str, outputs: &[&str]) {
    let (before, after) = (loaded(before), loaded(after));
    assert_eq!(before.popup(), after.popup());
    assert_eq!(after.bars().deprecated(), []);
    let names = |config: &Config| {
        config
            .bars()
            .iter()
            .map(|bar| bar.name().clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&before), names(&after));
    for (old, new) in before.bars().iter().zip(after.bars().iter()) {
        for output in outputs {
            same_on((old, new), output);
        }
    }
}

fn same_on((old, new): (&BarConfig, &BarConfig), output: &str) {
    for focus in [MonitorFocus::Focused, MonitorFocus::Unfocused] {
        assert_eq!(
            shown(old, output, focus),
            shown(new, output, focus),
            "{} on {output} {focus:?}",
            old.name().as_str()
        );
    }
}

/// Migrates `text`, checks the result against it on every monitor and returns it.
fn proven(text: &str, outputs: &[&str]) -> String {
    let out = migrated(text);
    same_on_every_monitor(text, &out, outputs);
    out
}

fn assert_refused(text: &str, said: &str) {
    let home = TestHome::new("migrate-refused");
    let path = written(&home, "config.toml", text);

    let error = migrate(&path, &["--write"]).unwrap_err();

    assert!(matches!(error, MigrateError::Mismatch(_)), "{error}");
    assert!(error.to_string().contains(said), "{error}");
    assert_eq!(read(&path), text);
    assert!(!backup_of(&path).exists());
}

/// A `[bar.a]` body and the `[surface.a]` body it becomes.
const ROWS: [(&str, &str); 6] = [
    (
        "edge = \"top\"\nlength = \"fill\"\nsize = 24\n",
        "anchor = \"top\"\nwidth = \"fill\"\nheight = 24\nexclusive = true\n",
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
        "edge = \"bottom\"\nlength = \"60%\"\nalign = \"start\"\n",
        "anchor = \"bottom_left\"\nwidth = \"60%\"\nheight = 30\nexclusive = true\n",
    ),
    (
        "edge = \"right\"\nsize = \"auto\"\nexclusive = false\n",
        "anchor = \"right\"\nwidth = \"auto\"\nheight = \"fill\"\nexclusive = false\n",
    ),
    // Thicker than long: the shape would give the left edge, so `edge` says top.
    (
        "length = 20\nsize = 40\nalign = \"start\"\n",
        "anchor = \"top_left\"\nwidth = 20\nheight = 40\nedge = \"top\"\nexclusive = true\n",
    ),
];

#[test]
fn test_each_row_of_the_table() {
    for (bar, surface) in ROWS {
        let out = proven(&format!("[bar.a]\n{bar}"), &["DP-1"]);
        let table: toml::Table = toml::from_str(&out).unwrap();
        let expected: toml::Table = toml::from_str(&format!("[surface.a]\n{surface}")).unwrap();
        assert_eq!(table, expected, "{out}");
    }
}

#[test]
fn test_comments_and_the_order_of_keys_survive() {
    let text = "# top\n[bar.a] # the bar\nmodule = \"m\"\n# where\nedge = \"left\" # side\n\
                size = 40 # thick\n# short\nlength = 300\nalign = \"end\" # down\nlayer = \"top\"\n";

    let out = proven(text, &["DP-1"]);

    assert_eq!(
        out,
        "# top\n[surface.a] # the bar\nmodule = \"m\"\n# where\n# down\nanchor = \"bottom_left\" \
         # side\nwidth = 40 # thick\n# short\nheight = 300\nexclusive = true\nlayer = \"top\"\n"
    );
}

#[test]
fn test_rules_that_move_and_resize_a_bar() {
    let text = "[bar.a]\nsize = 30\n\
                [[bar.a.rule]]\nfocused = false\nsize = 20\n\
                [[bar.a.rule]]\nmonitors = [\"eDP-1\"]\nedge = \"bottom\"\n\
                [[bar.a.rule]]\nmonitors = [\"HDMI-*\"]\nlength = 600\n";

    proven(text, &["DP-1", "eDP-1", "HDMI-1"]);
}

#[test]
fn test_a_rule_that_aligns_and_shortens_a_bar() {
    let text =
        "[bar.a]\n[[bar.a.rule]]\nmonitors = [\"DP-1\"]\nalign = \"end\"\nlength = \"50%\"\n";

    let out = proven(text, &["DP-1", "DP-2"]);

    assert!(out.contains("anchor = \"top_right\""), "{out}");
}

#[test]
fn test_a_rule_that_turns_a_bar_back() {
    let text = "[bar.a]\nsize = 40\n\
                [[bar.a.rule]]\nfocused = false\nedge = \"left\"\n\
                [[bar.a.rule]]\nmonitors = [\"DP-1\"]\nedge = \"bottom\"\n";

    proven(text, &["DP-1", "DP-2"]);
}

#[test]
fn test_a_rule_that_only_turns_the_bar_states_both_axes() {
    let text = "[bar.a]\nsize = 40\n[[bar.a.rule]]\nmonitors = [\"DP-1\"]\nedge = \"left\"\n";

    let out = proven(text, &["DP-1", "DP-2"]);

    assert!(
        out.contains("anchor = \"left\"\nwidth = 40\nheight = \"fill\"\n"),
        "{out}"
    );
}

#[test]
fn test_a_length_that_goes_back_to_fill_composes() {
    let text = "[bar.a]\nalign = \"end\"\n\
                [[bar.a.rule]]\nfocused = false\nlength = 600\n\
                [[bar.a.rule]]\nmonitors = [\"DP-1\"]\nlength = \"fill\"\n";

    proven(text, &["DP-1", "DP-2"]);
}

#[test]
fn test_a_rule_mix_with_no_surface_spelling_is_refused_and_named() {
    let text = "[bar.a]\n\
                [[bar.a.rule]]\nfocused = false\nedge = \"left\"\n\
                [[bar.a.rule]]\nmonitors = [\"eDP-1\"]\nsize = 40\n";

    assert_refused(text, "rules 1 and 2 together of bar \"a\"");
}

/// The first rule never shares a monitor with the second, so their mix is not looked at.
#[test]
fn test_rules_of_opposite_focus_are_never_mixed() {
    let text = "[bar.a]\n\
                [[bar.a.rule]]\nfocused = false\nedge = \"left\"\n\
                [[bar.a.rule]]\nfocused = true\nsize = 40\n";

    proven(text, &["DP-1"]);
}

#[test]
fn test_a_file_with_both_tables() {
    let text = "[surface.s]\nanchor = \"left\"\n\n# the old one\n[bar.b]\nedge = \"bottom\"\n\n\
                [surface.t]\nanchor = \"right\"\n";

    let out = proven(text, &["DP-1"]);

    assert_eq!(
        out,
        "[surface.s]\nanchor = \"left\"\n\n# the old one\n[surface.b]\nanchor = \"bottom\"\n\
         width = \"fill\"\nheight = 30\nexclusive = true\n\n[surface.t]\nanchor = \"right\"\n"
    );
}

#[test]
fn test_inline_and_dotted_tables() {
    for text in [
        "bar = { a = { edge = \"left\", size = 40, rule = [{ focused = false, size = 20 }] } }\n",
        "bar.a.edge = \"left\"\nbar.a.size = 40\n",
        "[bar]\na = { edge = \"left\" }\n",
        "surface = { s = { anchor = \"left\" } }\n[bar.a]\nsize = 40\n",
        "[surface.s]\nanchor = \"left\"\n[bar]\na = { size = 40 }\n",
    ] {
        proven(text, &["DP-1"]);
    }
}

#[test]
fn test_click_other_bar_is_renamed_in_both_tables_and_their_rules() {
    let text = "[surface.s]\ndismiss = [\"click_other_bar\"]\n\
                [[surface.s.rule]]\nfocused = false\ndismiss = [ \"click_outside\", \"click_other_bar\" ]\n\
                [bar.b]\ndismiss = [\"click_other_bar\"] # keep\n";

    let out = proven(text, &["DP-1"]);

    assert!(!out.contains("click_other_bar"), "{out}");
    assert_eq!(out.matches("click_other_surface").count(), 3, "{out}");
    assert!(out.contains("# keep"), "{out}");
}

#[test]
fn test_the_bar_option_of_drawer_toggle_is_renamed_wherever_it_is() {
    let text = "[modules.drawer_toggle]\nbar = \"d\" # which\n\
                [surface.s.modules.drawer_toggle]\nbar = \"d\"\n\
                [[surface.s.rule]]\nmonitors = [\"DP-1\"]\nmodules = { drawer_toggle = { bar = \"d\" } }\n";

    let out = migrated(text);

    assert_eq!(out, text.replace("bar = ", "surface = "));
}

#[test]
fn test_surface_wins_over_the_bar_option_and_says_so() {
    let home = TestHome::new("migrate-drawer-both");
    let text = "[modules.drawer_toggle]\nbar = \"a\"\nsurface = \"b\"\n";
    let path = written(&home, "config.toml", text);

    let outcome = migrate(&path, &[]).unwrap();

    assert_eq!(
        outcome.stdout(),
        "[modules.drawer_toggle]\nsurface = \"b\"\n"
    );
    assert!(
        outcome
            .stderr()
            .contains("[modules.drawer_toggle] was removed"),
        "{}",
        outcome.stderr()
    );
}

#[test]
fn test_migrating_twice_changes_nothing() {
    let once = migrated("[bar.a]\nsize = 40\n[[bar.a.rule]]\nfocused = false\nsize = 20\n");

    assert_eq!(migrated(&once), once);
}

#[test]
fn test_the_input_and_direction_of_a_surface_are_left_as_written() {
    let surface = "[surface.s]\ninput = \"drawn\" # gaps\n\
                   [surface.s.animation]\nkind = \"slide\"\ndirection = \"left\"\n\
                   [[surface.s.rule]]\nfocused = false\ninput = \"none\"\n\
                   animation = { direction = \"right\" }\n";
    let text = format!("{surface}[bar.b]\nedge = \"bottom\"\n");

    let out = proven(&text, &["DP-1"]);

    assert!(out.starts_with(surface), "{out}");
}
