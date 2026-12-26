//! Every size token of `base.css` themes the built-ins (#550): overriding it in a user's own
//! `base.css` changes how a built-in module is drawn.

use crate::case::Orientation;
use crate::composed::case_of;
use crate::render::{Drawn, Painter};
use crate::scene::Scene;

const BASE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/styles/base.css"
));

/// Kept as part of the spacing scale, although no built-in sheet uses it.
const UNUSED: &str = "--space-4";

/// Each token, a value it does not have, and the row of the matrix that shows it.
const OVERRIDES: [(&str, &str, &str, &str); 18] = [
    ("--space-1", "20px", "metrics_popup", "default"),
    ("--space-2", "20px", "metrics", "default"),
    ("--space-3", "30px", "mpris_popup", "default"),
    ("--radius-sm", "12px", "metrics_popup", "default"),
    ("--radius-md", "24px", "mpris_popup", "default"),
    ("--text-sm", "18px", "metrics", "default"),
    ("--text-md", "18px", "battery", "default"),
    ("--text-lg", "22px", "drawer_toggle", "long-text"),
    ("--text-xl", "40px", "mpris_card", "no-cover"),
    ("--row-height", "36px", "drawer_toggle", "default"),
    ("--icon-size", "32px", "drawer_toggle", "default"),
    ("--card-width", "500px", "calendar", "default"),
    ("--popup-width", "500px", "quick_actions", "default"),
    ("--border-width", "6px", "mpris_popup", "default"),
    ("--slider-track", "12px", "mpris_popup", "default"),
    ("--slider-handle", "20px", "mpris_popup", "default"),
    ("--progress-size", "16px", "metrics_popup", "default"),
    ("--cover-size", "96px", "mpris_popup", "default"),
];

/// The size tokens `base.css` declares: its custom properties that are a length.
fn declared() -> Vec<&'static str> {
    BASE.lines()
        .filter(|line| line.trim_end().ends_with("px;"))
        .filter_map(|line| line.trim().split_once(':'))
        .map(|(name, _)| name)
        .filter(|name| name.starts_with("--"))
        .collect()
}

/// `base.css` with `token` declared as `value`.
fn overridden(token: &str, value: &str) -> String {
    let declaration = format!("    {token}:");
    BASE.lines()
        .map(|line| {
            if line.starts_with(&declaration) {
                format!("{declaration} {value};\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect()
}

/// The row drawn under `base`, or under the built-in sheet.
fn drawn(painter: &Painter, (module, name): (&str, &str), base: Option<&str>) -> Drawn {
    let case = case_of(module, name).unwrap();
    let scene = Scene::set_up(&case, Orientation::Horizontal, "lua").unwrap();
    if let Some(base) = base {
        scene.theme(base).unwrap();
    }
    painter.draw(&case, &scene).unwrap()
}

#[test]
fn the_table_overrides_every_size_token_of_base_css() {
    let listed: Vec<&str> = OVERRIDES.iter().map(|(token, ..)| *token).collect();
    let used: Vec<&str> = declared()
        .into_iter()
        .filter(|token| *token != UNUSED)
        .collect();
    assert_eq!(listed, used);
}

#[test]
fn overriding_any_size_token_changes_a_built_in_module() {
    let painter = Painter::new().unwrap();
    let unchanged: Vec<&str> = OVERRIDES
        .iter()
        .filter(|(token, value, module, name)| {
            let before = drawn(&painter, (module, name), None);
            let after = drawn(&painter, (module, name), Some(&overridden(token, value)));
            before.size() == after.size() && before.image() == after.image()
        })
        .map(|(token, ..)| *token)
        .collect();
    assert_eq!(unchanged, Vec::<&str>::new());
}

#[test]
fn a_token_of_a_users_base_css_changes_a_built_in_layout() {
    let painter = Painter::new().unwrap();
    let row = ("systray", "default");
    let before = drawn(&painter, row, None).size();
    let themed = overridden("--row-height", "36px");
    let after = drawn(&painter, row, Some(&themed)).size();
    assert!(after.width() > before.width(), "{before:?} {after:?}");
}
