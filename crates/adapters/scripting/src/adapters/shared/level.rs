//! The rule of `sys.format.level`: which item of a list stands for a value from 0 to 100.
use super::format::{FormatError, FormatValue, a_number, wrong};
use cranky_primitives::numeric::{f64_to_i64, i64_to_f64};

/// The 0-based position, in a list of `count` items, of the one that stands for `value` on a 0 to
/// 100 scale: `floor(value * count / 100)`, the value clamped to the scale (`NaN` reads as 0) and
/// the last item at 100. `None` for an empty list. A `count` of `None` is an argument that is not
/// a list.
pub(in crate::adapters) fn level(
    value: &FormatValue,
    count: Option<usize>,
) -> Result<Option<usize>, FormatError> {
    let amount = a_number(value, ("level", "value"))?;
    let count = count.ok_or_else(|| wrong(("level", "items"), "a list"))?;
    Ok(count.checked_sub(1).map(|last| position(amount, last)))
}

/// The position for `amount` in a list whose last position is `last`.
fn position(amount: f64, last: usize) -> usize {
    let amount = if amount.is_nan() {
        0.0
    } else {
        amount.clamp(0.0, 100.0)
    };
    let count = i64::try_from(last).unwrap_or(i64::MAX).saturating_add(1);
    let index = f64_to_i64((amount * i64_to_f64(count) / 100.0).floor());
    usize::try_from(index).map_or(0, |index| index.min(last))
}

#[cfg(test)]
mod tests {
    use super::FormatValue::{Fraction, Text, Whole};
    use super::*;

    #[test]
    fn test_level_picks_the_item_of_the_value_on_a_scale_of_100() {
        let cases = [
            (Whole(0), 3, Some(0)),
            (Whole(33), 3, Some(0)),
            (Whole(34), 3, Some(1)),
            (Whole(66), 3, Some(1)),
            (Whole(67), 3, Some(2)),
            (Whole(100), 3, Some(2)),
            (Whole(130), 3, Some(2)),
            (Whole(-5), 3, Some(0)),
            (Fraction(33.4), 3, Some(1)),
            (Fraction(f64::NAN), 3, Some(0)),
            (Fraction(f64::INFINITY), 3, Some(2)),
            (Whole(20), 5, Some(1)),
            (Whole(99), 5, Some(4)),
            (Whole(50), 1, Some(0)),
            (Whole(50), 0, None),
        ];
        for (value, count, expected) in cases {
            assert_eq!(
                level(&value, Some(count)).unwrap(),
                expected,
                "{value:?} of {count}"
            );
        }
    }

    #[test]
    fn test_level_names_the_argument_of_the_wrong_kind() {
        let value = level(&Text("50".to_owned()), Some(3)).unwrap_err();
        assert_eq!(
            value.to_string(),
            "sys.format.level: expected value to be a number"
        );
        let items = level(&Whole(50), None).unwrap_err();
        assert_eq!(
            items.to_string(),
            "sys.format.level: expected items to be a list"
        );
    }
}
