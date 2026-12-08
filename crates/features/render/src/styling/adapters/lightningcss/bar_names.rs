//! Makes `:horizontal` and `:vertical` parseable.
//!
//! lightningcss reads both as scrollbar pseudo-classes and refuses any rule that uses them outside
//! `::-webkit-scrollbar`, which would fail the whole stylesheet. So their source text is rewritten
//! into custom pseudo-classes, which it accepts, before it parses, and the selector compiler maps
//! those back to the bar's orientation.

/// The custom pseudo-class standing for `:horizontal`.
pub(super) const HORIZONTAL: &str = "-cranky-horizontal";
/// The custom pseudo-class standing for `:vertical`.
pub(super) const VERTICAL: &str = "-cranky-vertical";

/// Each name that is rewritten and the custom pseudo-class that replaces it.
const REWRITES: [(&str, &str); 2] = [("horizontal", HORIZONTAL), ("vertical", VERTICAL)];

/// What the scanner does with the text at the start of what is left of the source.
struct Step {
    /// How many bytes of the source this step covers.
    len: usize,
    /// The custom pseudo-class written instead of them, or `None` to keep them.
    replacement: Option<String>,
}

impl Step {
    const fn keep(len: usize) -> Self {
        Self {
            len,
            replacement: None,
        }
    }
}

/// `css` with every `:horizontal` and `:vertical` pseudo-class written as a custom one; comments,
/// strings and pseudo-elements such as `::vertical` are left alone, and no line moves.
pub(super) fn rewrite_bar_pseudo_classes(css: &str) -> String {
    let mut rewritten = String::with_capacity(css.len());
    let mut rest = css;
    while !rest.is_empty() {
        let step = step_at(rest);
        let (covered, tail) = rest.split_at_checked(step.len).unwrap_or((rest, ""));
        rewritten.push_str(step.replacement.as_deref().unwrap_or(covered));
        rest = tail;
    }
    rewritten
}

/// The step at the start of `rest`, which is not empty.
fn step_at(rest: &str) -> Step {
    if rest.starts_with("/*") {
        return Step::keep(comment_len(rest));
    }
    let first = rest.chars().next();
    if let Some(quote) = first.filter(|character| matches!(character, '"' | '\'')) {
        return Step::keep(string_len(rest, quote));
    }
    if rest.starts_with("::") {
        return Step::keep(2);
    }
    if let Some(step) = rest.strip_prefix(':').and_then(rewrite_after_colon) {
        return step;
    }
    Step::keep(first.map_or(rest.len(), char::len_utf8))
}

/// The step that rewrites the pseudo-class `after` (what follows a `:`) names, if it names one of
/// the two and not a longer identifier that starts with it.
fn rewrite_after_colon(after: &str) -> Option<Step> {
    REWRITES.iter().find_map(|(name, custom)| {
        names(after, name).then(|| Step {
            len: name.len().saturating_add(1),
            replacement: Some(format!(":{custom}")),
        })
    })
}

/// Whether `text` starts with the identifier `name`, in any case, and not a longer one.
fn names(text: &str, name: &str) -> bool {
    let starts = text
        .get(..name.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(name));
    let ends = text
        .get(name.len()..)
        .and_then(|tail| tail.chars().next())
        .is_none_or(|next| !(next.is_alphanumeric() || matches!(next, '-' | '_')));
    starts && ends
}

/// The length of the comment `rest` starts with, up to its end or the end of the source.
fn comment_len(rest: &str) -> usize {
    rest.get(2..)
        .and_then(|tail| tail.find("*/"))
        .map_or(rest.len(), |end| end.saturating_add(4))
}

/// The length of the string `rest` starts with, quoted by `quote`, up to its closing quote or the
/// end of the source.
fn string_len(rest: &str, quote: char) -> usize {
    let mut escaped = false;
    for (index, character) in rest.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == quote {
            return index.saturating_add(quote.len_utf8());
        }
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_both_names_become_custom_pseudo_classes_in_any_case() {
        assert_eq!(
            rewrite_bar_pseudo_classes(".a:horizontal, .b:Vertical:hover {}"),
            ".a:-cranky-horizontal, .b:-cranky-vertical:hover {}"
        );
    }

    #[test]
    fn test_a_longer_identifier_is_left_alone() {
        let css = ".a:vertical-thing, .b:horizontals {}";
        assert_eq!(rewrite_bar_pseudo_classes(css), css);
    }

    #[test]
    fn test_pseudo_elements_comments_and_strings_are_left_alone() {
        let css = "a::vertical { content: \":vertical\"; b: ':horizontal'; } /* :vertical */";
        assert_eq!(rewrite_bar_pseudo_classes(css), css);
    }

    #[test]
    fn test_an_escaped_quote_does_not_end_a_string() {
        let css = r#"a { content: "\":vertical"; } .b:vertical {}"#;
        assert_eq!(
            rewrite_bar_pseudo_classes(css),
            r#"a { content: "\":vertical"; } .b:-cranky-vertical {}"#
        );
    }

    #[test]
    fn test_unterminated_comments_and_strings_end_with_the_source_and_text_is_kept() {
        assert_eq!(
            rewrite_bar_pseudo_classes("a { /* :vertical"),
            "a { /* :vertical"
        );
        assert_eq!(
            rewrite_bar_pseudo_classes("a { b: \":vertical"),
            "a { b: \":vertical"
        );
    }

    #[test]
    fn test_multibyte_text_and_line_breaks_survive() {
        let css = "/* ação */\n.é:vertical {\n}\n";
        assert_eq!(
            rewrite_bar_pseudo_classes(css),
            "/* ação */\n.é:-cranky-vertical {\n}\n"
        );
    }
}
