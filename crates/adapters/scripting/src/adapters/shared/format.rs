//! What both engines share of `sys.format`: how a script's values are written as text, and the
//! error a wrong argument raises.
use super::script_time::ScriptTime;
use cranky_primitives::numeric::{f64_to_i64, i64_to_f64};

/// The ellipsis `truncate` writes when a script gives none.
const DEFAULT_ELLIPSIS: &str = "…";

/// The units `bytes` steps through, each 1024 times the one before.
const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// A script value as `sys.format` reads it, whichever engine it came from.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::adapters) enum FormatValue {
    /// An integer.
    Whole(i64),
    /// A float.
    Fraction(f64),
    /// A string.
    Text(String),
    /// No value: Lua's `nil` or a missing argument, Rhai's `()`.
    Absent,
    /// Anything else: a table, a map, a boolean, a function.
    Other,
}

/// A `sys.format` argument of the wrong kind; its text is the script error of both engines.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("sys.format.{function}: expected {argument} to be {expected}")]
pub(in crate::adapters) struct FormatError {
    function: &'static str,
    argument: &'static str,
    expected: &'static str,
}

/// The function and the argument a value is read for, to name them in an error.
pub(super) type Slot = (&'static str, &'static str);

/// What `sys.format.bytes` writes: `value` divided by 1024 while it is at least 1024, up to
/// `TB`, with one decimal and its unit.
pub(in crate::adapters) fn bytes(value: &FormatValue) -> Result<String, FormatError> {
    let mut amount = a_number(value, ("bytes", "value"))?;
    let mut unit = "B";
    for next in UNITS.iter().skip(1) {
        if amount < 1024.0 {
            break;
        }
        amount /= 1024.0;
        unit = next;
    }
    Ok(format!("{amount:.1} {unit}"))
}

/// What `sys.format.number` writes: `value` with `decimals` digits after the point, as printf
/// rounds, `decimals` clamped to `0..=15`.
pub(in crate::adapters) fn number(
    value: &FormatValue,
    decimals: &FormatValue,
) -> Result<String, FormatError> {
    let amount = a_number(value, ("number", "value"))?;
    let places = clamped(a_whole_number(decimals, ("number", "decimals"))?, 15);
    Ok(format!("{amount:.places$}"))
}

/// What `sys.format.pad` writes: the whole number `value` with zeros after its sign up to `width`
/// characters, `width` clamped to `0..=1024`.
pub(in crate::adapters) fn pad(
    value: &FormatValue,
    width: &FormatValue,
) -> Result<String, FormatError> {
    let digits = a_whole_number(value, ("pad", "value"))?;
    let width = clamped(a_whole_number(width, ("pad", "width"))?, 1024);
    Ok(format!("{digits:0width$}"))
}

/// What `sys.format.truncate` writes: `text` when it has at most `max_chars` characters,
/// otherwise its head, without the whitespace at its end, and `ellipsis` (`…` when absent), all
/// within `max_chars` characters.
pub(in crate::adapters) fn truncate(
    text: &FormatValue,
    max_chars: &FormatValue,
    ellipsis: &FormatValue,
) -> Result<String, FormatError> {
    let text = a_string(text, ("truncate", "text"))?;
    let limit = a_whole_number(max_chars, ("truncate", "max_chars"))?;
    let limit = usize::try_from(limit.max(0)).unwrap_or(usize::MAX);
    let ellipsis = match ellipsis {
        FormatValue::Absent => DEFAULT_ELLIPSIS,
        other => a_string(other, ("truncate", "ellipsis"))?,
    };
    Ok(cut(text, limit, ellipsis))
}

/// `text` cut to `limit` characters, the ellipsis included.
fn cut(text: &str, limit: usize, ellipsis: &str) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mark = ellipsis.chars().count();
    if limit <= mark {
        return ellipsis.chars().take(limit).collect();
    }
    let head: String = text.chars().take(limit.saturating_sub(mark)).collect();
    format!("{}{ellipsis}", head.trim_end())
}

/// What `sys.format.slug` writes: `text` with every character outside `[A-Za-z0-9_-]` replaced
/// by a `-`.
pub(in crate::adapters) fn slug(text: &FormatValue) -> Result<String, FormatError> {
    let text = a_string(text, ("slug", "text"))?;
    Ok(text
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                character
            } else {
                '-'
            }
        })
        .collect())
}

/// What `sys.format.upper` writes: `text` with every letter in capitals, not only the ASCII ones.
pub(in crate::adapters) fn upper(text: &FormatValue) -> Result<String, FormatError> {
    a_string(text, ("upper", "text")).map(str::to_uppercase)
}

/// What `sys.format.time` writes, as `pattern` says: the time `source` holds, or the instant
/// `unix` (seconds since the Unix epoch) when there is one.
pub(in crate::adapters) fn time(
    source: &ScriptTime,
    pattern: &FormatValue,
    unix: &FormatValue,
) -> Result<String, FormatError> {
    let pattern = a_string(pattern, ("time", "pattern"))?;
    Ok(match unix {
        FormatValue::Absent => source.format(pattern),
        value => source.format_at(pattern, a_whole_number(value, ("time", "unix"))?),
    })
}

/// The error of the argument in `slot` not being `expected`.
pub(super) const fn wrong(slot: Slot, expected: &'static str) -> FormatError {
    FormatError {
        function: slot.0,
        argument: slot.1,
        expected,
    }
}

/// `value` as a float, when it is an integer or a float.
pub(super) fn a_number(value: &FormatValue, slot: Slot) -> Result<f64, FormatError> {
    match value {
        FormatValue::Whole(whole) => Ok(i64_to_f64(*whole)),
        FormatValue::Fraction(fraction) => Ok(*fraction),
        _ => Err(wrong(slot, "a number")),
    }
}

/// `value` as an integer, when it is one or a finite float with no fraction.
fn a_whole_number(value: &FormatValue, slot: Slot) -> Result<i64, FormatError> {
    match value {
        FormatValue::Whole(whole) => Ok(*whole),
        FormatValue::Fraction(fraction) if is_whole(*fraction) => Ok(f64_to_i64(*fraction)),
        _ => Err(wrong(slot, "a whole number")),
    }
}

/// Whether `fraction` is finite and has nothing after the point.
const fn is_whole(fraction: f64) -> bool {
    fraction.is_finite() && fraction.trunc().to_bits() == fraction.to_bits()
}

/// `value` as text, when it is a string.
fn a_string(value: &FormatValue, slot: Slot) -> Result<&str, FormatError> {
    match value {
        FormatValue::Text(text) => Ok(text),
        _ => Err(wrong(slot, "a string")),
    }
}

/// `whole` brought into `0..=max`.
fn clamped(whole: i64, max: i64) -> usize {
    usize::try_from(whole.clamp(0, max)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::FormatValue::{Absent, Fraction, Text, Whole};
    use super::*;
    use cranky_events::signals::{SignalHub, SignalKind};
    use cranky_time::LocalTime;

    fn text(value: &str) -> FormatValue {
        Text(value.to_owned())
    }

    #[test]
    fn test_bytes_step_by_1024_up_to_tb_with_one_decimal() {
        let cases = [
            (Whole(0), "0.0 B"),
            (Whole(250), "250.0 B"),
            (Whole(1023), "1023.0 B"),
            (Whole(1024), "1.0 KB"),
            (Whole(1536), "1.5 KB"),
            (Fraction(1_048_576.0), "1.0 MB"),
            (Fraction(1024.0_f64.powi(4) * 2048.0), "2048.0 TB"),
            (Whole(-5), "-5.0 B"),
        ];
        for (input, expected) in cases {
            assert_eq!(bytes(&input).unwrap(), expected);
        }
    }

    #[test]
    fn test_number_rounds_as_printf_does_and_clamps_its_decimals() {
        let cases = [
            (Fraction(0.25), Whole(1), "0.2"),
            (Fraction(0.35), Whole(1), "0.3"),
            (Fraction(2.5), Whole(0), "2"),
            (Fraction(3.5), Whole(0), "4"),
            (Fraction(62.5), Whole(0), "62"),
            (Whole(7), Whole(2), "7.00"),
            (Fraction(-0.04), Whole(1), "-0.0"),
            (Fraction(1.5), Whole(-3), "2"),
            (Fraction(1.5), Whole(400), "1.500000000000000"),
            (Fraction(1.0), Fraction(2.0), "1.00"),
        ];
        for (value, decimals, expected) in cases {
            assert_eq!(number(&value, &decimals).unwrap(), expected);
        }
    }

    #[test]
    fn test_pad_puts_zeros_after_the_sign_and_never_cuts() {
        let cases = [
            (Whole(5), Whole(2), "05"),
            (Whole(-5), Whole(3), "-05"),
            (Whole(123), Whole(2), "123"),
            (Fraction(5.0), Whole(2), "05"),
            (Whole(5), Whole(-1), "5"),
        ];
        for (value, width, expected) in cases {
            assert_eq!(pad(&value, &width).unwrap(), expected);
        }
        assert_eq!(pad(&Whole(5), &Whole(5000)).unwrap().chars().count(), 1024);
    }

    fn cut_text(input: &str, limit: i64, mark: &FormatValue) -> String {
        truncate(&text(input), &Whole(limit), mark).unwrap()
    }

    #[test]
    fn test_truncate_counts_characters_and_keeps_the_ellipsis_inside_the_limit() {
        let cases = [
            ("abcdefghijklmnop", "abcdefghijklmnop"),
            ("chromium-browser-renderer", "chromium-browse…"),
            ("Ünïcödé-prözéss-nämé", "Ünïcödé-prözéss…"),
            ("Isolated Web    Content", "Isolated Web…"),
            ("Isolated Web\u{a0}\u{a0}\u{a0}Content", "Isolated Web…"),
            (
                "Isolated Web\u{3000}\u{3000}\u{3000}Content",
                "Isolated Web…",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(cut_text(input, 16, &Absent), expected);
        }
        let dotted = cut_text(&"x".repeat(60), 30, &text("..."));
        assert_eq!(dotted.chars().count(), 30);
        assert!(dotted.ends_with("..."));
        assert_eq!(cut_text("abcdefghij", 4, &text("")), "abcd");
    }

    #[test]
    fn test_truncate_with_a_limit_no_longer_than_the_ellipsis_cuts_the_ellipsis() {
        let dots = text("...");
        assert_eq!(cut_text("abcdef", 2, &dots), "..");
        assert_eq!(cut_text("abcdef", 0, &Absent), "");
        assert_eq!(cut_text("abcdef", -3, &Absent), "");
        assert_eq!(cut_text("ab", 0, &dots), "");
        assert_eq!(cut_text("", 0, &Absent), "");
        assert_eq!(cut_text("abc", 3, &text("......")), "abc");
    }

    #[test]
    fn test_slug_replaces_each_other_character_with_one_dash() {
        let cases = [
            ("special:magic", "special-magic"),
            ("a_b-C9", "a_b-C9"),
            ("é !", "---"),
            ("", ""),
        ];
        for (input, expected) in cases {
            assert_eq!(slug(&text(input)).unwrap(), expected);
        }
    }

    #[test]
    fn test_time_writes_the_recorded_time() {
        let hub = SignalHub::new(cranky_config::domain::Config::default());
        hub.time_tx().send(LocalTime::utc(1_785_249_045)).unwrap();
        let source = ScriptTime::default();
        source.record(&hub, &[SignalKind::Time]);
        let written = time(&source, &text("%Y-%m-%d %T"), &Absent).unwrap();
        assert_eq!(written, "2026-07-28 14:30:45");
        let other = time(&source, &text("%F %T"), &Whole(60)).unwrap();
        assert_eq!(other, "1970-01-01 00:01:00");
    }

    /// The message of the error `result` holds.
    fn failure(result: Result<String, FormatError>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn test_a_wrong_number_names_the_function_the_argument_and_what_it_expected() {
        let cases = [
            (
                failure(bytes(&text("12"))),
                "bytes: expected value to be a number",
            ),
            (
                failure(number(&Absent, &Whole(1))),
                "number: expected value to be a number",
            ),
            (
                failure(number(&Whole(1), &Fraction(2.5))),
                "number: expected decimals to be a whole number",
            ),
        ];
        for (message, expected) in cases {
            assert_eq!(message, format!("sys.format.{expected}"));
        }
    }

    #[test]
    fn test_a_wrong_pad_argument_names_what_it_expected() {
        let cases = [
            (
                failure(pad(&Fraction(1.5), &Whole(2))),
                "pad: expected value to be a whole number",
            ),
            (
                failure(pad(&Fraction(f64::NAN), &Whole(2))),
                "pad: expected value to be a whole number",
            ),
            (
                failure(pad(&Whole(5), &text("2"))),
                "pad: expected width to be a whole number",
            ),
        ];
        for (message, expected) in cases {
            assert_eq!(message, format!("sys.format.{expected}"));
        }
    }

    #[test]
    fn test_a_wrong_truncate_argument_names_what_it_expected() {
        let cases = [
            (
                failure(truncate(&Whole(1), &Whole(5), &Absent)),
                "truncate: expected text to be a string",
            ),
            (
                failure(truncate(&text("abc"), &text("2"), &Absent)),
                "truncate: expected max_chars to be a whole number",
            ),
            (
                failure(truncate(&text("abc"), &Whole(2), &Whole(1))),
                "truncate: expected ellipsis to be a string",
            ),
        ];
        for (message, expected) in cases {
            assert_eq!(message, format!("sys.format.{expected}"));
        }
    }

    #[test]
    fn test_a_wrong_slug_or_time_argument_names_what_it_expected() {
        let source = ScriptTime::default();
        let cases = [
            (
                failure(slug(&Whole(12))),
                "slug: expected text to be a string",
            ),
            (
                failure(time(&source, &Absent, &Absent)),
                "time: expected pattern to be a string",
            ),
            (
                failure(time(&source, &text("%T"), &text("60"))),
                "time: expected unix to be a whole number",
            ),
        ];
        for (message, expected) in cases {
            assert_eq!(message, format!("sys.format.{expected}"));
        }
    }
}
