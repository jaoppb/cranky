//! `overflow-y` through the cascade: rules, `var()` and what takes it back.
use super::support::{parse, resolve};
use crate::styling::domain::{ElementIdentity, ElementQuery, OverflowY};

/// The overflow a `flex` element gets from the sheet `css`.
fn overflow(css: &str) -> Option<OverflowY> {
    let sheet = parse("test", css);
    let query = ElementQuery::new(ElementIdentity::new("flex", None, &[]), &[], None);
    resolve(sheet.as_ref(), &query).overflow_y()
}

#[test]
fn a_rule_reaches_the_computed_style() {
    assert_eq!(overflow(""), None);
    assert_eq!(
        overflow("flex { overflow-y: auto; }"),
        Some(OverflowY::Scroll)
    );
    assert_eq!(
        overflow("flex { overflow-y: auto; } flex { overflow-y: hidden; }"),
        Some(OverflowY::Hidden)
    );
}

#[test]
fn a_var_gives_the_overflow() {
    let css = "flex { --scrolling: scroll; overflow-y: var(--scrolling); }";

    assert_eq!(overflow(css), Some(OverflowY::Scroll));
}

#[test]
fn a_var_that_gives_no_value_unsets_the_overflow() {
    for declaration in ["var(--missing)", "var(--wrong)"] {
        let css = format!(
            "flex {{ --wrong: paged; overflow-y: scroll; }} flex {{ overflow-y: {declaration}; }}"
        );

        assert_eq!(overflow(&css), None, "{declaration}");
    }
}
