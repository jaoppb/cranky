//! Clears what a property that does not inherit set on a [`ComputedStyle`].
use super::super::box_model::{BorderPart, Side, border_property};
use super::struct_def::ComputedStyle;

impl ComputedStyle {
    /// Clears every field `property` names, so that it has its initial value. `border-image`
    /// names none: without its gradient the border keeps its colour.
    pub(crate) fn unset(&mut self, property: &str) {
        match property {
            "background" | "background-color" => self.background = None,
            "box-sizing" => self.box_sizing = None,
            "background-clip" => self.background_clip = None,
            "border-radius" => self.border_radius = None,
            "opacity" => self.opacity = None,
            "object-fit" => self.object_fit = None,
            "overflow-y" => self.overflow_y = None,
            "line-clamp" => self.line_clamp = None,
            "display" => self.display = None,
            "position" => self.position = None,
            _ => match border_property(property) {
                Some((sides, part)) => self.unset_border(sides, part),
                None => self.unset_box(property),
            },
        }
    }

    fn unset_border(&mut self, sides: &[Side], part: BorderPart) {
        for &side in sides {
            self.unset_border_side(side, part);
        }
    }

    fn unset_border_side(&mut self, side: Side, part: BorderPart) {
        if part != BorderPart::Color {
            *self.border_widths.get_mut(side) = None;
        }
        if part != BorderPart::Width {
            *self.border_colors.get_mut(side) = None;
        }
    }

    /// Clears the sizes, spacing and gaps `property` names.
    fn unset_box(&mut self, property: &str) {
        match property {
            "width" => self.width = None,
            "height" => self.height = None,
            "min-width" => self.min_width = None,
            "min-height" => self.min_height = None,
            "max-width" => self.max_width = None,
            "max-height" => self.max_height = None,
            "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => {
                self.padding = None;
            }
            "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
                self.margin = None;
            }
            _ => self.unset_gap_and_flex(property),
        }
    }

    fn unset_gap_and_flex(&mut self, property: &str) {
        match property {
            "gap" => (self.gap, self.row_gap, self.column_gap) = (None, None, None),
            "row-gap" => self.row_gap = None,
            "column-gap" => self.column_gap = None,
            "flex" => (self.flex_grow, self.flex_shrink, self.flex_basis) = (None, None, None),
            "flex-grow" => self.flex_grow = None,
            "flex-shrink" => self.flex_shrink = None,
            "flex-basis" => self.flex_basis = None,
            _ => self.unset_alignment(property),
        }
    }

    /// Clears the flex direction, alignment and grid container properties.
    fn unset_alignment(&mut self, property: &str) {
        match property {
            "flex-direction" => self.flex_direction = None,
            "justify-content" => self.justify_content = None,
            "align-items" => self.align_items = None,
            "align-self" => self.align_self = None,
            "align-content" => self.align_content = None,
            "justify-items" => self.justify_items = None,
            "justify-self" => self.justify_self = None,
            _ => self.unset_tracks(property),
        }
    }

    fn unset_tracks(&mut self, property: &str) {
        match property {
            "grid-template-columns" => self.grid_template_columns = None,
            "grid-template-rows" => self.grid_template_rows = None,
            "grid-auto-columns" => self.grid_auto_columns = None,
            "grid-auto-rows" => self.grid_auto_rows = None,
            "grid-auto-flow" => self.grid_auto_flow = None,
            _ => {}
        }
    }
}
