//! Converts a styled node's computed style into a taffy `Style`, and the layout enums into their
//! taffy counterparts.

use super::grid_converter::{
    grid_auto_flow_to_taffy, grid_line_placement_to_taffy, grid_track_to_template_component,
    grid_track_to_track_sizing_function,
};
use super::tree_builder::apply_node_dimensions;
use crate::layout_engine::domain::{
    AlignItems, BoxMargin, FlexDirection, Gap, JustifyContent, PositionType, StyledNode,
};
use crate::styling::domain::{BoxSizing, ComputedStyle, CssLength, DisplayMode, Side};
use cranky_canvas::ports::text::TextMeasurer;
use cranky_config::domain::BorderSize;
use cranky_primitives::numeric::f64_to_f32;
use taffy::geometry::Size as TaffySize;
use taffy::style::{
    AlignItems as TaffyAlignItems, BoxSizing as TaffyBoxSizing,
    FlexDirection as TaffyFlexDirection, JustifyContent as TaffyJustifyContent,
};
use taffy::style::{Dimension, LengthPercentage, LengthPercentageAuto, Style};

/// The display mode `node` is laid out in: its style's, else grid for a grid node and flex for
/// any other.
const fn display_mode_of(computed: &ComputedStyle, node: &StyledNode) -> DisplayMode {
    match (computed.display(), node) {
        (Some(mode), _) => mode,
        (None, StyledNode::Grid { .. }) => DisplayMode::Grid,
        (None, _) => DisplayMode::Flex,
    }
}

fn apply_display_mode(style: &mut Style, computed: &ComputedStyle, node: &StyledNode) {
    match display_mode_of(computed, node) {
        DisplayMode::Grid => {
            style.display = taffy::style::Display::Grid;
            apply_grid_tracks(style, computed);
            apply_grid_flow_and_alignment(style, computed);
        }
        DisplayMode::Flex => {
            style.display = taffy::style::Display::Flex;
            style.flex_direction = computed.flex_direction().unwrap_or_default().into();
        }
        DisplayMode::None => {
            style.display = taffy::style::Display::None;
        }
    }
}

/// Sets the grid container's explicit and implicit row and column tracks the style declares.
fn apply_grid_tracks(style: &mut Style, computed: &ComputedStyle) {
    if let Some(cols) = computed.grid_template_columns() {
        style.grid_template_columns = cols.iter().map(grid_track_to_template_component).collect();
    }
    if let Some(rows) = computed.grid_template_rows() {
        style.grid_template_rows = rows.iter().map(grid_track_to_template_component).collect();
    }
    if let Some(auto_cols) = computed.grid_auto_columns() {
        style.grid_auto_columns = auto_cols
            .iter()
            .map(grid_track_to_track_sizing_function)
            .collect();
    }
    if let Some(auto_rows) = computed.grid_auto_rows() {
        style.grid_auto_rows = auto_rows
            .iter()
            .map(grid_track_to_track_sizing_function)
            .collect();
    }
}

/// Sets the grid container's auto-placement flow and item and content alignment the style
/// declares.
fn apply_grid_flow_and_alignment(style: &mut Style, computed: &ComputedStyle) {
    if let Some(flow) = computed.grid_auto_flow() {
        style.grid_auto_flow = grid_auto_flow_to_taffy(flow);
    }
    if let Some(justify_items) = computed.justify_items() {
        style.justify_items = justify_items.into();
    }
    if let Some(align_content) = computed.align_content() {
        style.align_content = align_content.into();
    }
}

fn apply_sizing_and_flex(style: &mut Style, computed: &ComputedStyle) {
    apply_grid_placement(style, computed);
    apply_size_bounds(style, computed);
    apply_flex_item(style, computed);
}

/// Places the node in its grid parent's lines and justifies it there, as the style declares.
fn apply_grid_placement(style: &mut Style, computed: &ComputedStyle) {
    if let Some(col) = computed.grid_column() {
        style.grid_column = grid_line_placement_to_taffy(*col);
    }
    if let Some(row) = computed.grid_row() {
        style.grid_row = grid_line_placement_to_taffy(*row);
    }
    if let Some(justify_self) = computed.justify_self() {
        style.justify_self = Some(justify_self.into());
    }
}

/// Sets the width and height the style declares, and their minimum and maximum.
fn apply_size_bounds(style: &mut Style, computed: &ComputedStyle) {
    if let Some(width) = computed.width() {
        style.size.width = width.into();
    }
    if let Some(height) = computed.height() {
        style.size.height = height.into();
    }
    if let Some(min_width) = computed.min_width() {
        style.min_size.width = min_width.into();
    }
    if let Some(max_width) = computed.max_width() {
        style.max_size.width = max_width.into();
    }
    if let Some(min_height) = computed.min_height() {
        style.min_size.height = min_height.into();
    }
    if let Some(max_height) = computed.max_height() {
        style.max_size.height = max_height.into();
    }
}

/// Sets how the node grows, shrinks, starts and aligns itself as a flex item, as the style
/// declares.
fn apply_flex_item(style: &mut Style, computed: &ComputedStyle) {
    if let Some(flex_grow) = computed.flex_grow() {
        style.flex_grow = flex_grow.value();
    }
    if let Some(flex_shrink) = computed.flex_shrink() {
        style.flex_shrink = flex_shrink.value();
    }
    if let Some(flex_basis) = computed.flex_basis() {
        style.flex_basis = flex_basis.into();
    }
    if let Some(as_) = computed.align_self() {
        style.align_self = Some(as_.into());
    }
}

/// The border widths taffy reserves, so content is laid out inside them.
fn border_of(computed: &ComputedStyle) -> taffy::geometry::Rect<LengthPercentage> {
    let width =
        |side| LengthPercentage::length(computed.border_width(side).map_or(0.0, BorderSize::value));
    taffy::geometry::Rect {
        left: width(Side::Left),
        right: width(Side::Right),
        top: width(Side::Top),
        bottom: width(Side::Bottom),
    }
}

/// What taffy measures a declared size by; a border box unless the style says otherwise.
fn box_sizing_of(computed: &ComputedStyle) -> TaffyBoxSizing {
    match computed.box_sizing().unwrap_or_default() {
        BoxSizing::BorderBox => TaffyBoxSizing::BorderBox,
        BoxSizing::ContentBox => TaffyBoxSizing::ContentBox,
    }
}

/// The gap between columns and between rows: each axis's own gap, else the shorthand, else zero.
fn gaps_of(computed: &ComputedStyle) -> TaffySize<LengthPercentage> {
    let length = |gap: Option<&Gap>| {
        gap.map_or_else(
            || LengthPercentage::length(0.0),
            |gap| LengthPercentage::length(f64_to_f32(gap.value())),
        )
    };
    TaffySize {
        width: length(computed.column_gap().or_else(|| computed.gap())),
        height: length(computed.row_gap().or_else(|| computed.gap())),
    }
}

/// Lets a container with `overflow-y` be shorter than its content, which it clips.
const fn apply_overflow(style: &mut Style, node: &StyledNode) {
    let container = matches!(node, StyledNode::Flex { .. } | StyledNode::Grid { .. });
    if container && node.style().overflow_y().is_some() {
        style.overflow.y = taffy::style::Overflow::Hidden;
    }
}

#[must_use]
pub(super) fn node_to_style(node: &StyledNode, measurer: &mut dyn TextMeasurer) -> Style {
    let computed = node.style();
    let mut style = Style {
        position: computed.position().unwrap_or_default().into(),
        padding: computed
            .padding()
            .map_or_else(taffy::geometry::Rect::zero, Into::into),
        margin: computed
            .margin()
            .map_or_else(taffy::geometry::Rect::zero, Into::into),
        border: border_of(computed),
        box_sizing: box_sizing_of(computed),
        gap: gaps_of(computed),
        justify_content: computed
            .justify_content()
            .map_or_else(Default::default, Into::into),
        align_items: computed
            .align_items()
            .map_or_else(Default::default, Into::into),
        ..Default::default()
    };

    apply_display_mode(&mut style, computed, node);
    apply_overflow(&mut style, node);
    apply_sizing_and_flex(&mut style, computed);
    apply_node_dimensions(&mut style, node, measurer);

    style
}

impl From<FlexDirection> for TaffyFlexDirection {
    fn from(dir: FlexDirection) -> Self {
        match dir {
            FlexDirection::Row => Self::Row,
            FlexDirection::Column => Self::Column,
        }
    }
}

impl From<JustifyContent> for TaffyJustifyContent {
    fn from(justify: JustifyContent) -> Self {
        match justify {
            JustifyContent::Start => Self::FLEX_START,
            JustifyContent::End => Self::FLEX_END,
            JustifyContent::Center => Self::CENTER,
            JustifyContent::SpaceBetween => Self::SPACE_BETWEEN,
            JustifyContent::SpaceAround => Self::SPACE_AROUND,
            JustifyContent::SpaceEvenly => Self::SPACE_EVENLY,
        }
    }
}

impl From<AlignItems> for TaffyAlignItems {
    fn from(align: AlignItems) -> Self {
        match align {
            AlignItems::Start => Self::FLEX_START,
            AlignItems::End => Self::FLEX_END,
            AlignItems::Center => Self::CENTER,
            AlignItems::Stretch => Self::STRETCH,
        }
    }
}

impl From<PositionType> for taffy::style::Position {
    fn from(position: PositionType) -> Self {
        match position {
            PositionType::Relative => Self::Relative,
            PositionType::Absolute => Self::Absolute,
        }
    }
}

impl From<&BoxMargin> for taffy::geometry::Rect<LengthPercentage> {
    fn from(padding: &BoxMargin) -> Self {
        Self {
            left: LengthPercentage::length(f64_to_f32(padding.left())),
            right: LengthPercentage::length(f64_to_f32(padding.right())),
            top: LengthPercentage::length(f64_to_f32(padding.top())),
            bottom: LengthPercentage::length(f64_to_f32(padding.bottom())),
        }
    }
}

impl From<&BoxMargin> for taffy::geometry::Rect<taffy::style::LengthPercentageAuto> {
    fn from(margin: &BoxMargin) -> Self {
        Self {
            left: LengthPercentage::length(f64_to_f32(margin.left())).into(),
            right: LengthPercentage::length(f64_to_f32(margin.right())).into(),
            top: LengthPercentage::length(f64_to_f32(margin.top())).into(),
            bottom: LengthPercentage::length(f64_to_f32(margin.bottom())).into(),
        }
    }
}

impl From<&Gap> for TaffySize<LengthPercentage> {
    fn from(gap: &Gap) -> Self {
        Self {
            width: LengthPercentage::length(f64_to_f32(gap.value())),
            height: LengthPercentage::length(f64_to_f32(gap.value())),
        }
    }
}

impl From<CssLength> for LengthPercentageAuto {
    fn from(length: CssLength) -> Self {
        match length {
            CssLength::Pixels(pixels) => Self::length(pixels),
            CssLength::Percent(percent) => Self::percent(percent / 100.0),
            CssLength::Auto => Self::auto(),
            // The same first-pass placeholder as `Dimension`'s: only the absolute part.
            CssLength::Calc { px, .. } => Self::length(px),
        }
    }
}

impl From<CssLength> for Dimension {
    fn from(length: CssLength) -> Self {
        match length {
            CssLength::Pixels(pixels) => Self::length(pixels),
            CssLength::Percent(percent) => Self::percent(percent / 100.0),
            CssLength::Auto => Self::auto(),
            // First-pass placeholder: taffy has no native calc() hook this
            // crate can use without unsafe code (see mod.rs), so a `Calc`
            // dimension starts as just its absolute part. `mod.rs`'s second
            // layout pass overwrites this once the containing block's size
            // — needed to resolve `percent` — is known.
            CssLength::Calc { px, .. } => Self::length(px),
        }
    }
}
