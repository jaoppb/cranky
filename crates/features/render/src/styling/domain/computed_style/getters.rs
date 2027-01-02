//! Read accessors on [`ComputedStyle`], used by layout and paint.
use super::super::box_model::{BackgroundClip, BoxSizing, Side};
use super::super::values::WhiteSpace;
use super::struct_def::ComputedStyle;
use crate::layout_engine::domain::{
    AlignItems, BoxMargin, FlexDirection, Gap, JustifyContent, PositionType,
};
use crate::styling::domain::grid_types::{DisplayMode, GridAutoFlow, GridLinePlacement, GridTrack};
use crate::styling::domain::values::StyleWeight;
use crate::styling::domain::values::{CssLength, FlexGrow, FlexShrink, ObjectFit, OverflowY};
use cranky_canvas::ports::text::LineLimit;
use cranky_canvas::ports::text::TextFont;
use cranky_config::domain::{
    AxisMargins, BorderRadius, BorderSize, FontFamily, FontSize, FontWeight,
};
use cranky_primitives::TextAlign;
use cranky_primitives::color::DrawingColor;
use cranky_primitives::numeric::{f64_to_f32, f64_to_i64};

impl ComputedStyle {
    /// The background paint, if the style sets one.
    #[must_use]
    pub const fn background(&self) -> Option<&DrawingColor> {
        self.background.as_ref()
    }
    #[must_use]
    pub(crate) const fn color(&self) -> Option<&DrawingColor> {
        self.color.as_ref()
    }
    #[must_use]
    pub(crate) const fn accent_color(&self) -> Option<&DrawingColor> {
        self.accent_color.as_ref()
    }
    /// The font family the element's text is set in, if any.
    #[must_use]
    pub const fn font_family(&self) -> Option<&FontFamily> {
        self.font_family.as_ref()
    }
    #[must_use]
    pub(crate) const fn text_align(&self) -> Option<TextAlign> {
        self.text_align
    }

    #[must_use]
    pub(crate) const fn white_space(&self) -> Option<WhiteSpace> {
        self.white_space
    }

    /// The lines a text in this style keeps when it wraps at its box's width, or `None` when it
    /// does not wrap.
    #[must_use]
    pub fn wrapping(&self) -> Option<LineLimit> {
        (self.white_space == Some(WhiteSpace::PreWrap))
            .then(|| self.line_clamp.unwrap_or(LineLimit::Unlimited))
    }

    /// The width left for glyphs in a box `box_width` wide once the padding and border are
    /// taken off it.
    #[must_use]
    pub(crate) fn content_width(&self, box_width: u32) -> u32 {
        let insets = self.content_insets();
        let whole = |edge: f64| u32::try_from(f64_to_i64(edge.max(0.0))).unwrap_or(0);
        box_width.saturating_sub(whole(insets.left()).saturating_add(whole(insets.right())))
    }
    /// The size the element's text is set at, if any.
    #[must_use]
    pub const fn font_size(&self) -> Option<FontSize> {
        self.font_size
    }
    /// The weight the element's text is set in, if any: always set when a rule or an ancestor
    /// declares one and the style is resolved.
    #[must_use]
    pub const fn font_weight(&self) -> Option<FontWeight> {
        match self.font_weight {
            Some(StyleWeight::Absolute(weight)) => Some(weight),
            Some(StyleWeight::Bolder | StyleWeight::Lighter) | None => None,
        }
    }
    /// The font the element's text is both measured and drawn in.
    #[must_use]
    pub const fn text_font(&self) -> TextFont<'_> {
        TextFont::new(self.font_family(), self.font_size()).with_weight(self.font_weight())
    }
    #[must_use]
    pub(crate) const fn border_width(&self, side: Side) -> Option<BorderSize> {
        *self.border_widths.get(side)
    }
    #[must_use]
    pub(crate) const fn border_color(&self, side: Side) -> Option<&DrawingColor> {
        self.border_colors.get(side).as_ref()
    }
    /// How much of the border box a declared width and height leave out, as (across, down):
    /// the padding and border under `box-sizing: content-box`, and nothing otherwise.
    #[must_use]
    pub(crate) fn outside_declared_size(&self) -> (f32, f32) {
        if self.box_sizing.unwrap_or_default() == BoxSizing::BorderBox {
            return (0.0, 0.0);
        }
        let insets = self.content_insets();
        (
            f64_to_f32(insets.left() + insets.right()),
            f64_to_f32(insets.top() + insets.bottom()),
        )
    }
    #[must_use]
    pub(crate) const fn background_clip(&self) -> Option<BackgroundClip> {
        self.background_clip
    }
    #[must_use]
    pub(crate) const fn box_sizing(&self) -> Option<BoxSizing> {
        self.box_sizing
    }
    #[must_use]
    pub(crate) const fn border_radius(&self) -> Option<BorderRadius> {
        self.border_radius
    }
    #[must_use]
    pub(crate) const fn width(&self) -> Option<CssLength> {
        self.width
    }
    #[must_use]
    pub(crate) const fn height(&self) -> Option<CssLength> {
        self.height
    }
    /// The width that sizes the box itself: `None` when none is declared and when it is `auto`,
    /// which both leave the content to size it.
    #[must_use]
    pub(crate) fn declared_width(&self) -> Option<CssLength> {
        self.width.filter(|length| *length != CssLength::Auto)
    }
    /// The height that sizes the box itself, as [`Self::declared_width`] does the width.
    #[must_use]
    pub(crate) fn declared_height(&self) -> Option<CssLength> {
        self.height.filter(|length| *length != CssLength::Auto)
    }
    #[must_use]
    pub(crate) const fn min_width(&self) -> Option<CssLength> {
        self.min_width
    }
    #[must_use]
    pub(crate) const fn min_height(&self) -> Option<CssLength> {
        self.min_height
    }
    #[must_use]
    pub(crate) const fn max_width(&self) -> Option<CssLength> {
        self.max_width
    }
    #[must_use]
    pub(crate) const fn max_height(&self) -> Option<CssLength> {
        self.max_height
    }
    #[must_use]
    pub(crate) const fn padding(&self) -> Option<&BoxMargin> {
        self.padding.as_ref()
    }
    /// How far the content box lies inside the border box on each side: the padding, none when
    /// negative, plus the border width.
    #[must_use]
    pub fn content_insets(&self) -> BoxMargin {
        let border = |side| {
            self.border_width(side)
                .map_or(0.0, |size| f64::from(size.value()).max(0.0))
        };
        let padding = self.padding.clone().unwrap_or_default();
        let inset = |edge: f64, side| edge.max(0.0) + border(side);
        BoxMargin::new(
            AxisMargins::new(
                inset(padding.top(), Side::Top),
                inset(padding.bottom(), Side::Bottom),
            ),
            AxisMargins::new(
                inset(padding.left(), Side::Left),
                inset(padding.right(), Side::Right),
            ),
        )
    }
    #[must_use]
    pub(crate) const fn margin(&self) -> Option<&BoxMargin> {
        self.margin.as_ref()
    }
    #[must_use]
    pub(crate) const fn gap(&self) -> Option<&Gap> {
        self.gap.as_ref()
    }
    #[must_use]
    pub(crate) const fn column_gap(&self) -> Option<&Gap> {
        self.column_gap.as_ref()
    }
    #[must_use]
    pub(crate) const fn row_gap(&self) -> Option<&Gap> {
        self.row_gap.as_ref()
    }
    /// The element's `display`, if declared.
    #[must_use]
    pub const fn display(&self) -> Option<DisplayMode> {
        self.display
    }
    /// The main axis of a flex container, if declared.
    #[must_use]
    pub const fn flex_direction(&self) -> Option<FlexDirection> {
        self.flex_direction
    }
    #[must_use]
    pub(crate) const fn justify_content(&self) -> Option<JustifyContent> {
        self.justify_content
    }
    /// How the container places its children on the cross axis, if declared.
    #[must_use]
    pub const fn align_items(&self) -> Option<AlignItems> {
        self.align_items
    }
    #[must_use]
    pub(crate) const fn justify_items(&self) -> Option<AlignItems> {
        self.justify_items
    }
    #[must_use]
    pub(crate) const fn justify_self(&self) -> Option<AlignItems> {
        self.justify_self
    }
    #[must_use]
    pub(crate) const fn align_content(&self) -> Option<JustifyContent> {
        self.align_content
    }
    #[must_use]
    pub(crate) fn grid_template_columns(&self) -> Option<&[GridTrack]> {
        self.grid_template_columns.as_deref()
    }
    #[must_use]
    pub(crate) fn grid_template_rows(&self) -> Option<&[GridTrack]> {
        self.grid_template_rows.as_deref()
    }
    #[must_use]
    pub(crate) fn grid_auto_columns(&self) -> Option<&[GridTrack]> {
        self.grid_auto_columns.as_deref()
    }
    #[must_use]
    pub(crate) fn grid_auto_rows(&self) -> Option<&[GridTrack]> {
        self.grid_auto_rows.as_deref()
    }
    #[must_use]
    pub(crate) const fn grid_auto_flow(&self) -> Option<GridAutoFlow> {
        self.grid_auto_flow
    }
    #[must_use]
    pub(crate) const fn grid_column(&self) -> Option<&GridLinePlacement> {
        self.grid_column.as_ref()
    }
    #[must_use]
    pub(crate) const fn grid_row(&self) -> Option<&GridLinePlacement> {
        self.grid_row.as_ref()
    }
    #[must_use]
    pub(crate) const fn overflow_y(&self) -> Option<OverflowY> {
        self.overflow_y
    }

    #[must_use]
    pub(crate) const fn object_fit(&self) -> Option<ObjectFit> {
        self.object_fit
    }

    /// The cursor the pointer takes over the element, declared or inherited; `None` is `auto`.
    #[must_use]
    pub const fn cursor(&self) -> Option<cranky_primitives::cursor::CursorShape> {
        self.cursor
    }
    #[must_use]
    pub(crate) const fn position(&self) -> Option<PositionType> {
        self.position
    }
    #[must_use]
    pub(crate) const fn flex_grow(&self) -> Option<FlexGrow> {
        self.flex_grow
    }
    #[must_use]
    pub(crate) const fn flex_shrink(&self) -> Option<FlexShrink> {
        self.flex_shrink
    }
    #[must_use]
    pub(crate) const fn flex_basis(&self) -> Option<CssLength> {
        self.flex_basis
    }
    #[must_use]
    pub(crate) const fn align_self(&self) -> Option<AlignItems> {
        self.align_self
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;
    use crate::styling::domain::values::Opacity;

    impl ComputedStyle {
        #[must_use]
        pub(crate) const fn opacity(&self) -> Option<Opacity> {
            self.opacity
        }
    }
}
