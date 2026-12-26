//! The clean-up of the text an app sends: markup, control characters and length.

/// The most bytes kept of an app name, a summary or an action label.
const MAX_LINE_BYTES: usize = 256;
/// The most bytes kept of a body.
const MAX_BODY_BYTES: usize = 4096;
/// The entities of a body and what each stands for.
const ENTITIES: [(&str, char); 5] = [
    ("amp;", '&'),
    ("lt;", '<'),
    ("gt;", '>'),
    ("quot;", '"'),
    ("apos;", '\''),
];
/// What a tag that breaks a line holds, in any case.
const BREAKS: [&str; 3] = ["br", "br/", "br /"];

/// `text` on one line: a line break or a tab is a space, any other control character is gone, and
/// at most 256 bytes are kept.
pub(super) fn line(text: &str) -> String {
    let clean = text.chars().filter_map(|character| match character {
        '\n' | '\t' => Some(' '),
        _ => (!character.is_control()).then_some(character),
    });
    cut(clean.collect(), MAX_LINE_BYTES)
}

/// `text` as a body: its tags gone, `<br>` a line break and its entities decoded, a tab a space,
/// any control character but a line break gone, and at most 4096 bytes kept.
pub(super) fn body(text: &str) -> String {
    let clean = unmarked(text)
        .chars()
        .filter_map(|character| match character {
            '\n' => Some('\n'),
            '\t' => Some(' '),
            _ => (!character.is_control()).then_some(character),
        })
        .collect();
    cut(clean, MAX_BODY_BYTES)
}

/// `text` without its markup, in one pass.
///
/// A tag ends at the first `>` after it opens, so it is looked for in the pieces that end with
/// one: text full of unclosed tags is still read once.
fn unmarked(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for piece in text.split_inclusive('>') {
        let Some((before, tag)) = piece.strip_suffix('>').and_then(split_tag) else {
            decode(piece, &mut clean);
            continue;
        };
        decode(before, &mut clean);
        if BREAKS.iter().any(|name| tag.eq_ignore_ascii_case(name)) {
            clean.push('\n');
        }
    }
    clean
}

/// What comes before the first tag opened in `piece`, and what that tag holds.
fn split_tag(piece: &str) -> Option<(&str, &str)> {
    piece.match_indices('<').find_map(|(start, _)| {
        let (before, marked) = piece.split_at(start);
        let tag = marked.strip_prefix('<')?;
        let name = tag.strip_prefix('/').unwrap_or(tag);
        name.starts_with(|first: char| first.is_ascii_alphabetic())
            .then_some((before, tag))
    })
}

/// Appends `text` to `clean`, each of the five entities decoded once.
fn decode(text: &str, clean: &mut String) {
    let mut pieces = text.split('&');
    clean.push_str(pieces.next().unwrap_or_default());
    for piece in pieces {
        let entity = ENTITIES
            .iter()
            .find_map(|(name, stands_for)| Some((*stands_for, piece.strip_prefix(name)?)));
        let (first, rest) = entity.unwrap_or(('&', piece));
        clean.push(first);
        clean.push_str(rest);
    }
}

/// `text` cut to `limit` bytes at a character boundary.
fn cut(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        let end = (0..=limit)
            .rev()
            .find(|end| text.is_char_boundary(*end))
            .unwrap_or(0);
        text.truncate(end);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_cut_backs_off_to_a_character_boundary() {
        let summary = format!("{}é", "a".repeat(255));
        assert_eq!(line(&summary), "a".repeat(255));
        let long = format!("{}é", "a".repeat(4095));
        assert_eq!(body(&long), "a".repeat(4095));
        assert_eq!(line(&"a".repeat(256)).len(), 256);
        assert_eq!(body(&"a".repeat(4097)).len(), 4096);
    }

    #[test]
    fn test_the_cut_counts_the_text_that_is_left() {
        let marked = format!("<b></b>{}", "a".repeat(4096));
        assert_eq!(body(&marked).len(), 4096);
        let controlled = format!("\0{}", "a".repeat(256));
        assert_eq!(line(&controlled).len(), 256);
    }

    #[test]
    fn test_line_breaks_stay_in_a_body_and_become_spaces_elsewhere() {
        assert_eq!(body("a\nb\r\nc\td"), "a\nb\nc d");
        assert_eq!(line("a\nb\r\nc\td"), "a b c d");
    }

    #[test]
    fn test_other_control_characters_are_dropped() {
        let text = "a\0b\u{1b}c\u{7f}d\re";
        assert_eq!(body(text), "abcde");
        assert_eq!(line(text), "abcde");
    }

    #[test]
    fn test_a_body_loses_its_tags_and_keeps_its_line_breaks() {
        assert_eq!(body("<b>bold</b>"), "bold");
        assert_eq!(body("<a href=\"x\">link</a>"), "link");
        assert_eq!(body("a<br>b<br/>c<BR />d"), "a\nb\nc\nd");
        assert_eq!(body("a </br> < <i>b"), "a  < b");
    }

    #[test]
    fn test_each_entity_is_decoded_once() {
        assert_eq!(body("&amp; &lt; &gt; &quot; &apos;"), "& < > \" '");
        assert_eq!(body("&amp;lt;"), "&lt;");
        assert_eq!(body("&lt;b&gt;"), "<b>");
    }

    #[test]
    fn test_malformed_markup_is_kept_as_text() {
        for text in [
            "a < b",
            "<3",
            "<>",
            "a <b",
            "a > b",
            "</ >",
            "&nope; &#39; & &amp",
        ] {
            assert_eq!(body(text), text);
        }
    }

    #[test]
    fn test_markup_is_kept_outside_a_body() {
        assert_eq!(line("<b>Hi</b> &amp;"), "<b>Hi</b> &amp;");
    }

    #[test]
    fn test_a_flood_of_unclosed_tags_is_cut_like_any_text() {
        assert_eq!(body(&"<a".repeat(500_000)).len(), 4096);
    }
}
