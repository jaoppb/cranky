//! Write accessors on [`ComputedStyle`], used by the CSS adapter and the cascade to declare
//! property values.
use super::super::box_model::{BackgroundClip, BoxSizing, Side};
use super::super::values::WhiteSpace;
use super::struct_def::ComputedStyle;
use crate::layout_engine::domain::{
    AlignItems, BoxMargin, FlexDirection, Gap, JustifyContent, PositionType,
};
use crate::styling::domain::grid_types::{DisplayMode, GridAutoFlow, GridLinePlacement, GridTrack};
use crate::styling::domain::values::{
    CssLength, FlexGrow, FlexShrink, ObjectFit, Opacity, OverflowY, StyleWeight,
};
use cranky_canvas::ports::text::LineLimit;
use cranky_config::domain::{BorderRadius, BorderSize, FontFamily, FontSize};
use cranky_primitives::TextAlign;
use cranky_primitives::color::DrawingColor;

impl ComputedStyle {
    pub(crate) fn set_background(&mut self, background: DrawingColor) {
        self.background = Some(background);
    }
    pub(crate) const fn set_text_align(&mut self, align: TextAlign) {
        self.text_align = Some(align);
    }

    pub(crate) const fn set_white_space(&mut self, white_space: WhiteSpace) {
        self.white_space = Some(white_space);
    }

    pub(crate) const fn set_line_clamp(&mut self, limit: LineLimit) {
        self.line_clamp = Some(limit);
    }
    pub(crate) fn set_color(&mut self, color: DrawingColor) {
        self.color = Some(color);
    }
    pub(crate) fn set_accent_color(&mut self, color: DrawingColor) {
        self.accent_color = Some(color);
    }
    pub(crate) fn set_font_family(&mut self, font_family: FontFamily) {
        self.font_family = Some(font_family);
    }
    pub(crate) const fn set_font_size(&mut self, font_size: FontSize) {
        self.font_size = Some(font_size);
    }
    pub(crate) const fn set_font_weight(&mut self, font_weight: StyleWeight) {
        self.font_weight = Some(font_weight);
    }
    pub(crate) const fn set_border_width(&mut self, side: Side, width: BorderSize) {
        *self.border_widths.get_mut(side) = Some(width);
    }
    pub(crate) fn set_border_color(&mut self, side: Side, color: DrawingColor) {
        *self.border_colors.get_mut(side) = Some(color);
    }
    pub(crate) const fn set_background_clip(&mut self, clip: BackgroundClip) {
        self.background_clip = Some(clip);
    }
    pub(crate) const fn set_box_sizing(&mut self, box_sizing: BoxSizing) {
        self.box_sizing = Some(box_sizing);
    }
    pub(crate) const fn set_border_radius(&mut self, border_radius: BorderRadius) {
        self.border_radius = Some(border_radius);
    }
    pub(crate) const fn set_width(&mut self, width: CssLength) {
        self.width = Some(width);
    }
    pub(crate) const fn set_height(&mut self, height: CssLength) {
        self.height = Some(height);
    }
    pub(crate) const fn set_min_width(&mut self, min_width: CssLength) {
        self.min_width = Some(min_width);
    }
    pub(crate) const fn set_min_height(&mut self, min_height: CssLength) {
        self.min_height = Some(min_height);
    }
    pub(crate) const fn set_max_width(&mut self, max_width: CssLength) {
        self.max_width = Some(max_width);
    }
    pub(crate) const fn set_max_height(&mut self, max_height: CssLength) {
        self.max_height = Some(max_height);
    }
    pub(crate) const fn set_padding(&mut self, padding: BoxMargin) {
        self.padding = Some(padding);
    }
    /// Declares `margin` for all four sides, replacing any earlier value.
    pub const fn set_margin(&mut self, margin: BoxMargin) {
        self.margin = Some(margin);
    }
    pub(crate) const fn set_gap(&mut self, gap: Gap) {
        self.gap = Some(gap);
    }
    pub(crate) const fn set_column_gap(&mut self, column_gap: Gap) {
        self.column_gap = Some(column_gap);
    }
    pub(crate) const fn set_row_gap(&mut self, row_gap: Gap) {
        self.row_gap = Some(row_gap);
    }
    pub(crate) const fn set_display(&mut self, display: DisplayMode) {
        self.display = Some(display);
    }
    /// Declares `flex-direction`, the main axis children are laid out along.
    pub const fn set_flex_direction(&mut self, flex_direction: FlexDirection) {
        self.flex_direction = Some(flex_direction);
    }
    /// Declares `justify-content`, how children are distributed along the main axis.
    pub const fn set_justify_content(&mut self, justify_content: JustifyContent) {
        self.justify_content = Some(justify_content);
    }
    /// Declares `align-items`, how children are aligned on the cross axis.
    pub const fn set_align_items(&mut self, align_items: AlignItems) {
        self.align_items = Some(align_items);
    }
    pub(crate) const fn set_justify_items(&mut self, justify_items: AlignItems) {
        self.justify_items = Some(justify_items);
    }
    pub(crate) const fn set_justify_self(&mut self, justify_self: AlignItems) {
        self.justify_self = Some(justify_self);
    }
    pub(crate) const fn set_align_content(&mut self, align_content: JustifyContent) {
        self.align_content = Some(align_content);
    }
    pub(crate) fn set_grid_template_columns(&mut self, grid_template_columns: Vec<GridTrack>) {
        self.grid_template_columns = Some(grid_template_columns);
    }
    pub(crate) fn set_grid_template_rows(&mut self, grid_template_rows: Vec<GridTrack>) {
        self.grid_template_rows = Some(grid_template_rows);
    }
    pub(crate) fn set_grid_auto_columns(&mut self, grid_auto_columns: Vec<GridTrack>) {
        self.grid_auto_columns = Some(grid_auto_columns);
    }
    pub(crate) fn set_grid_auto_rows(&mut self, grid_auto_rows: Vec<GridTrack>) {
        self.grid_auto_rows = Some(grid_auto_rows);
    }
    pub(crate) const fn set_grid_auto_flow(&mut self, grid_auto_flow: GridAutoFlow) {
        self.grid_auto_flow = Some(grid_auto_flow);
    }
    pub(crate) const fn set_grid_column(&mut self, grid_column: GridLinePlacement) {
        self.grid_column = Some(grid_column);
    }
    pub(crate) const fn set_grid_row(&mut self, grid_row: GridLinePlacement) {
        self.grid_row = Some(grid_row);
    }
    pub(crate) const fn set_position(&mut self, position: PositionType) {
        self.position = Some(position);
    }
    /// Sets the cursor the element declares.
    pub const fn set_cursor(&mut self, cursor: cranky_primitives::cursor::CursorShape) {
        self.cursor = Some(cursor);
    }

    pub(crate) const fn set_overflow_y(&mut self, overflow_y: OverflowY) {
        self.overflow_y = Some(overflow_y);
    }

    pub(crate) const fn set_object_fit(&mut self, object_fit: ObjectFit) {
        self.object_fit = Some(object_fit);
    }
    pub(crate) const fn set_opacity(&mut self, opacity: Opacity) {
        self.opacity = Some(opacity);
    }
    pub(crate) const fn set_flex_grow(&mut self, flex_grow: FlexGrow) {
        self.flex_grow = Some(flex_grow);
    }
    pub(crate) const fn set_flex_shrink(&mut self, flex_shrink: FlexShrink) {
        self.flex_shrink = Some(flex_shrink);
    }
    pub(crate) const fn set_flex_basis(&mut self, flex_basis: CssLength) {
        self.flex_basis = Some(flex_basis);
    }
    pub(crate) const fn set_align_self(&mut self, align_self: AlignItems) {
        self.align_self = Some(align_self);
    }
}
