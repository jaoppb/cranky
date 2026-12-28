//! The cascaded, still unresolved lengths of the twenty-three length-bearing properties.
use super::super::box_model::{BorderPart, Side, Sides, border_property};
use super::declared_length::DeclaredLength;
use super::declared_parts::Cascade;

/// The twenty-three length-bearing properties that can carry `em`/`rem`.
///
/// Besides `font-size`, resolved separately since other lengths need its
/// result as their `em` base — tracked as `Cascade<DeclaredLength>` instead
/// of living directly on `ComputedStyle`, exactly like the four inheritable
/// fields in `DeclaredStyle`, and for the same reason: resolving `em`/`rem`
/// needs the element's own font size, which only exists once the cascade
/// has been folded for this element.
///
/// `apply` — turning these into concrete pixels on a `ComputedStyle` — lives
/// in `declared_lengths_apply.rs`.
#[derive(Debug, Clone, Default)]
pub(crate) struct DeclaredLengths {
    pub(super) width: Cascade<DeclaredLength>,
    pub(super) height: Cascade<DeclaredLength>,
    pub(super) min_width: Cascade<DeclaredLength>,
    pub(super) min_height: Cascade<DeclaredLength>,
    pub(super) max_width: Cascade<DeclaredLength>,
    pub(super) max_height: Cascade<DeclaredLength>,
    pub(super) flex_basis: Cascade<DeclaredLength>,
    pub(super) border_widths: Sides<Cascade<DeclaredLength>>,
    pub(super) border_radius: Cascade<DeclaredLength>,
    pub(super) gap: Cascade<DeclaredLength>,
    pub(super) column_gap: Cascade<DeclaredLength>,
    pub(super) row_gap: Cascade<DeclaredLength>,
    pub(super) padding_top: Cascade<DeclaredLength>,
    pub(super) padding_right: Cascade<DeclaredLength>,
    pub(super) padding_bottom: Cascade<DeclaredLength>,
    pub(super) padding_left: Cascade<DeclaredLength>,
    pub(super) margin_top: Cascade<DeclaredLength>,
    pub(super) margin_right: Cascade<DeclaredLength>,
    pub(super) margin_bottom: Cascade<DeclaredLength>,
    pub(super) margin_left: Cascade<DeclaredLength>,
}

macro_rules! setter {
    ($name:ident, $setter:ident) => {
        pub(crate) const fn $setter(&mut self, value: DeclaredLength) {
            self.$name = Cascade::Value(value);
        }
    };
}

impl DeclaredLengths {
    setter!(width, set_width);
    setter!(height, set_height);
    setter!(min_width, set_min_width);
    setter!(min_height, set_min_height);
    setter!(max_width, set_max_width);
    setter!(max_height, set_max_height);
    setter!(flex_basis, set_flex_basis);
    setter!(border_radius, set_border_radius);
    setter!(gap, set_gap);
    setter!(column_gap, set_column_gap);
    setter!(row_gap, set_row_gap);
    setter!(padding_top, set_padding_top);
    setter!(padding_right, set_padding_right);
    setter!(padding_bottom, set_padding_bottom);
    setter!(padding_left, set_padding_left);
    setter!(margin_top, set_margin_top);
    setter!(margin_right, set_margin_right);
    setter!(margin_bottom, set_margin_bottom);
    setter!(margin_left, set_margin_left);

    pub(crate) const fn set_border_width(&mut self, side: Side, value: DeclaredLength) {
        *self.border_widths.get_mut(side) = Cascade::Value(value);
    }

    /// Resets every length `property` names, so that it has no value.
    pub(crate) fn unset(&mut self, property: &str) {
        match property {
            "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => {
                reset(self.padding_named(property));
            }
            "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
                reset(self.margin_named(property));
            }
            _ => self.unset_sizes(property),
        }
    }

    /// The padding sides `property` names, all four for the shorthand.
    fn padding_named(&mut self, property: &str) -> Vec<&mut Cascade<DeclaredLength>> {
        let sides = [
            ("padding-top", &mut self.padding_top),
            ("padding-right", &mut self.padding_right),
            ("padding-bottom", &mut self.padding_bottom),
            ("padding-left", &mut self.padding_left),
        ];
        named(sides, property, "padding")
    }

    /// The margin sides `property` names, all four for the shorthand.
    fn margin_named(&mut self, property: &str) -> Vec<&mut Cascade<DeclaredLength>> {
        let sides = [
            ("margin-top", &mut self.margin_top),
            ("margin-right", &mut self.margin_right),
            ("margin-bottom", &mut self.margin_bottom),
            ("margin-left", &mut self.margin_left),
        ];
        named(sides, property, "margin")
    }

    /// Resets the box sizes `property` names, or else its border or gap lengths.
    fn unset_sizes(&mut self, property: &str) {
        let field = match property {
            "width" => &mut self.width,
            "height" => &mut self.height,
            "min-width" => &mut self.min_width,
            "min-height" => &mut self.min_height,
            "max-width" => &mut self.max_width,
            "max-height" => &mut self.max_height,
            "flex" | "flex-basis" => &mut self.flex_basis,
            _ => return self.unset_border_and_gap(property),
        };
        *field = Cascade::Initial;
    }

    fn unset_border_and_gap(&mut self, property: &str) {
        if let Some((sides, part)) = border_property(property) {
            return self.unset_border_widths(sides, part);
        }
        let fields = match property {
            "border-radius" => vec![&mut self.border_radius],
            "gap" => vec![&mut self.gap, &mut self.row_gap, &mut self.column_gap],
            "row-gap" => vec![&mut self.row_gap],
            "column-gap" => vec![&mut self.column_gap],
            _ => return,
        };
        reset(fields);
    }

    fn unset_border_widths(&mut self, sides: &[Side], part: BorderPart) {
        if part == BorderPart::Color {
            return;
        }
        for &side in sides {
            *self.border_widths.get_mut(side) = Cascade::Initial;
        }
    }

    pub(crate) fn merge_with(&mut self, other: &Self) {
        self.width.override_with(&other.width);
        self.height.override_with(&other.height);
        self.min_width.override_with(&other.min_width);
        self.min_height.override_with(&other.min_height);
        self.max_width.override_with(&other.max_width);
        self.max_height.override_with(&other.max_height);
        self.flex_basis.override_with(&other.flex_basis);
        for side in Side::ALL {
            self.border_widths
                .get_mut(side)
                .override_with(other.border_widths.get(side));
        }
        self.border_radius.override_with(&other.border_radius);
        self.gap.override_with(&other.gap);
        self.column_gap.override_with(&other.column_gap);
        self.row_gap.override_with(&other.row_gap);
        self.padding_top.override_with(&other.padding_top);
        self.padding_right.override_with(&other.padding_right);
        self.padding_bottom.override_with(&other.padding_bottom);
        self.padding_left.override_with(&other.padding_left);
        self.margin_top.override_with(&other.margin_top);
        self.margin_right.override_with(&other.margin_right);
        self.margin_bottom.override_with(&other.margin_bottom);
        self.margin_left.override_with(&other.margin_left);
    }
}

/// The fields `property` names among `sides`: every one when it is the `shorthand`.
fn named<'field>(
    sides: [(&str, &'field mut Cascade<DeclaredLength>); 4],
    property: &str,
    shorthand: &str,
) -> Vec<&'field mut Cascade<DeclaredLength>> {
    sides
        .into_iter()
        .filter(|(name, _)| property == shorthand || property == *name)
        .map(|(_, field)| field)
        .collect()
}

fn reset(fields: Vec<&mut Cascade<DeclaredLength>>) {
    for field in fields {
        *field = Cascade::Initial;
    }
}

#[cfg(test)]
mod tests {
    use super::super::declared_lengths_apply::FontSizeBases;
    use super::*;
    use cranky_config::domain::FontSize;

    #[test]
    fn test_merge_prefers_declared_over_not_declared() {
        let mut base = DeclaredLengths::default();
        base.set_width(DeclaredLength::Pixels(10.0));
        let mut later = DeclaredLengths::default();
        later.set_height(DeclaredLength::Pixels(20.0));

        base.merge_with(&later);

        let font_size = FontSize::new(14.0);
        let bases = FontSizeBases::new(font_size, font_size);
        assert_eq!(
            bases.resolve(base.width),
            Some(crate::styling::domain::CssLength::Pixels(10.0))
        );
        assert_eq!(
            bases.resolve(base.height),
            Some(crate::styling::domain::CssLength::Pixels(20.0))
        );
    }

    /// The twenty-three fields in declaration order, to compare two `DeclaredLengths` whole.
    fn fields(lengths: &DeclaredLengths) -> [Cascade<DeclaredLength>; 23] {
        [
            lengths.width,
            lengths.height,
            lengths.min_width,
            lengths.min_height,
            lengths.max_width,
            lengths.max_height,
            lengths.flex_basis,
            *lengths.border_widths.get(Side::Top),
            *lengths.border_widths.get(Side::Right),
            *lengths.border_widths.get(Side::Bottom),
            *lengths.border_widths.get(Side::Left),
            lengths.border_radius,
            lengths.gap,
            lengths.column_gap,
            lengths.row_gap,
            lengths.padding_top,
            lengths.padding_right,
            lengths.padding_bottom,
            lengths.padding_left,
            lengths.margin_top,
            lengths.margin_right,
            lengths.margin_bottom,
            lengths.margin_left,
        ]
    }

    /// The twenty-three setters, in declaration order.
    fn setters() -> [fn(&mut DeclaredLengths, DeclaredLength); 23] {
        [
            DeclaredLengths::set_width,
            DeclaredLengths::set_height,
            DeclaredLengths::set_min_width,
            DeclaredLengths::set_min_height,
            DeclaredLengths::set_max_width,
            DeclaredLengths::set_max_height,
            DeclaredLengths::set_flex_basis,
            |lengths, value| lengths.set_border_width(Side::Top, value),
            |lengths, value| lengths.set_border_width(Side::Right, value),
            |lengths, value| lengths.set_border_width(Side::Bottom, value),
            |lengths, value| lengths.set_border_width(Side::Left, value),
            DeclaredLengths::set_border_radius,
            DeclaredLengths::set_gap,
            DeclaredLengths::set_column_gap,
            DeclaredLengths::set_row_gap,
            DeclaredLengths::set_padding_top,
            DeclaredLengths::set_padding_right,
            DeclaredLengths::set_padding_bottom,
            DeclaredLengths::set_padding_left,
            DeclaredLengths::set_margin_top,
            DeclaredLengths::set_margin_right,
            DeclaredLengths::set_margin_bottom,
            DeclaredLengths::set_margin_left,
        ]
    }

    /// Every field declared through its own setter, each to `seed` plus its position, so no two
    /// fields hold the same length.
    fn every_length(seed: f32) -> DeclaredLengths {
        let mut lengths = DeclaredLengths::default();
        let mut value = seed;
        for setter in setters() {
            value += 1.0;
            setter(&mut lengths, DeclaredLength::Pixels(value));
        }
        lengths
    }

    #[test]
    fn test_merge_carries_every_declared_length() {
        let later = every_length(0.0);
        let mut base = DeclaredLengths::default();

        base.merge_with(&later);

        assert_eq!(fields(&base), fields(&later));
    }

    #[test]
    fn test_merge_keeps_every_length_the_later_rule_does_not_declare() {
        let mut base = every_length(0.0);

        base.merge_with(&DeclaredLengths::default());

        assert_eq!(fields(&base), fields(&every_length(0.0)));
    }

    #[test]
    fn test_merge_lets_the_later_rule_win_on_every_length() {
        let later = every_length(100.0);
        let mut base = every_length(0.0);

        base.merge_with(&later);

        assert_eq!(fields(&base), fields(&later));
    }

    #[test]
    fn test_merge_takes_a_later_css_wide_keyword_over_a_declared_length() {
        let mut base = every_length(0.0);
        let later = DeclaredLengths {
            width: Cascade::Initial,
            margin_left: Cascade::Inherit,
            ..DeclaredLengths::default()
        };

        base.merge_with(&later);

        assert_eq!(base.width, Cascade::Initial);
        assert_eq!(base.margin_left, Cascade::Inherit);
        assert_eq!(base.height, Cascade::Value(DeclaredLength::Pixels(2.0)));
    }
}
