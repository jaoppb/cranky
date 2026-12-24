//! Grid properties: `display`, gaps, container templates and item placement.

use super::box_model::parse_length_str;
use super::flex::justify_content_from_css;
use crate::layout_engine::domain::{AlignItems, Gap};
use crate::styling::domain::{ComputedStyle, DisplayMode, GridAutoFlow, GridTrack};
use crate::styling::domain::{GridEnds, GridLinePlacement, GridPlacement};
use lightningcss::properties::Property;
use lightningcss::stylesheet::PrinterOptions;

/// The trimmed name and value of a `name: value` declaration, or an empty name and the whole
/// text when it has no colon.
#[must_use]
fn split_declaration(full: &str) -> (&str, &str) {
    full.split_once(':')
        .map_or(("", full), |(property, value)| {
            (property.trim(), value.trim())
        })
}

#[must_use]
pub(crate) fn parse_single_placement(text: &str) -> GridPlacement {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("auto") {
        return GridPlacement::Auto;
    }
    if let Some(rest) = text.strip_prefix("span ")
        && let Ok(count) = rest.trim().parse::<u16>()
    {
        return GridPlacement::Span(count);
    }
    if let Ok(line) = text.parse::<i16>() {
        return GridPlacement::Line(line);
    }
    GridPlacement::Auto
}

#[must_use]
pub(crate) fn parse_line_placement(text: &str) -> GridLinePlacement {
    let text = text.trim();
    if let Some((start_s, end_s)) = text.split_once('/') {
        let start = parse_single_placement(start_s);
        let end = parse_single_placement(end_s);
        GridLinePlacement::new(start, end)
    } else {
        let placement = parse_single_placement(text);
        GridLinePlacement::new(placement, GridPlacement::Auto)
    }
}

#[must_use]
pub(crate) fn parse_single_track(text: &str) -> Option<GridTrack> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let track = keyword_track(text)
        .or_else(|| sized_track(text))
        .or_else(|| minmax_track(text));
    if track.is_none() {
        warn_if_font_relative(text);
    }
    track
}

/// `auto`, `min-content` or `max-content`, in any case.
const fn keyword_track(text: &str) -> Option<GridTrack> {
    if text.eq_ignore_ascii_case("auto") {
        Some(GridTrack::Auto)
    } else if text.eq_ignore_ascii_case("min-content") {
        Some(GridTrack::MinContent)
    } else if text.eq_ignore_ascii_case("max-content") {
        Some(GridTrack::MaxContent)
    } else {
        None
    }
}

/// A fraction, a percentage, or pixels with or without their `px`, checked in that order.
fn sized_track(text: &str) -> Option<GridTrack> {
    number_before(text, "fr")
        .map(GridTrack::Fraction)
        .or_else(|| number_before(text, "%").map(GridTrack::Percent))
        .or_else(|| number_before(text, "px").map(GridTrack::Pixels))
        .or_else(|| text.parse::<f32>().ok().map(GridTrack::Pixels))
}

/// The number written before `unit`, spaces between them allowed.
fn number_before(text: &str, unit: &str) -> Option<f32> {
    text.strip_suffix(unit)
        .and_then(|rest| rest.trim().parse::<f32>().ok())
}

/// `minmax(min, max)`, `None` unless both bounds are tracks themselves.
fn minmax_track(text: &str) -> Option<GridTrack> {
    let (min_str, max_str) = text
        .strip_prefix("minmax(")
        .and_then(|remainder| remainder.strip_suffix(')'))
        .and_then(|inner| inner.split_once(','))?;
    let min_t = parse_single_track(min_str.trim())?;
    let max_t = parse_single_track(max_str.trim())?;
    Some(GridTrack::MinMax(Box::new(min_t), Box::new(max_t)))
}

/// Warns when an unparsed track is an `em`/`rem` length.
///
/// `em`/`rem` grid tracks aren't resolved — that needs a per-element
/// font-size, but grid tracks are parsed into a plain `Vec<GridTrack>` with
/// no cascade-time resolution pass, unlike every other length-bearing
/// property in this renderer. Warn instead of silently dropping the
/// track, so the gap is visible rather than a track that just vanishes.
fn warn_if_font_relative(text: &str) {
    if let Some(rest) = text.strip_suffix("rem").or_else(|| text.strip_suffix("em"))
        && rest.trim().parse::<f32>().is_ok()
    {
        log_font_relative_track(text);
    }
}

/// Warns that an `em`/`rem` grid track is ignored.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_font_relative_track(text: &str) {
    tracing::warn!(
        value = %text,
        "em/rem is not supported in grid track sizes; ignoring this track"
    );
}

#[must_use]
pub(crate) fn parse_track_list(text: &str) -> Vec<GridTrack> {
    split_tracks(text)
        .iter()
        .filter_map(|token| repeat_track(token).or_else(|| parse_single_track(token)))
        .collect()
}

/// The whitespace-separated tokens of a track list, keeping whitespace inside parentheses.
fn split_tracks(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current_token = String::new();
    let mut paren_depth = 0usize;
    for character in text.chars() {
        if character.is_whitespace() && paren_depth == 0 {
            push_token(&mut tokens, &mut current_token);
        } else {
            paren_depth = depth_after(character, paren_depth);
            current_token.push(character);
        }
    }
    push_token(&mut tokens, &mut current_token);
    tokens
}

/// The parenthesis depth after `character`, never below zero.
const fn depth_after(character: char, depth: usize) -> usize {
    match character {
        '(' => depth.saturating_add(1),
        ')' => depth.saturating_sub(1),
        _ => depth,
    }
}

/// Moves `current_token`, trimmed, into `tokens` unless it is blank.
fn push_token(tokens: &mut Vec<String>, current_token: &mut String) {
    if !current_token.trim().is_empty() {
        tokens.push(current_token.trim().to_string());
        current_token.clear();
    }
}

/// `repeat(count, tracks)` with a numeric count and at least one track it can parse.
fn repeat_track(token: &str) -> Option<GridTrack> {
    let (count_str, track_str) = token
        .strip_prefix("repeat(")
        .and_then(|remainder| remainder.strip_suffix(')'))
        .and_then(|inner| inner.split_once(','))?;
    let count = count_str.trim().parse::<u16>().ok()?;
    let sub_tracks = parse_track_list(track_str.trim());
    (!sub_tracks.is_empty()).then_some(GridTrack::Repeat(count, sub_tracks))
}

pub(crate) fn apply_display_and_gap_properties(
    style: &mut ComputedStyle,
    prop: &Property<'_>,
) -> bool {
    let Ok(full) = prop.to_css_string(false, PrinterOptions::default()) else {
        return false;
    };
    let (name, val) = split_declaration(&full);
    match name {
        "display" => apply_display(style, val),
        "column-gap" => {
            style.set_column_gap(Gap::new(f64::from(parse_length_str(val))));
            true
        }
        "row-gap" => {
            style.set_row_gap(Gap::new(f64::from(parse_length_str(val))));
            true
        }
        _ => false,
    }
}

/// Sets `display` and reports it handled only for `grid`, `flex` and `none`.
fn apply_display(style: &mut ComputedStyle, val: &str) -> bool {
    let mode = match val {
        "grid" => DisplayMode::Grid,
        "flex" => DisplayMode::Flex,
        "none" => DisplayMode::None,
        _ => return false,
    };
    style.set_display(mode);
    true
}

pub(crate) fn apply_grid_container_properties(
    style: &mut ComputedStyle,
    prop: &Property<'_>,
) -> bool {
    let Ok(full) = prop.to_css_string(false, PrinterOptions::default()) else {
        return false;
    };
    let (name, val) = split_declaration(&full);
    match name {
        "grid-template-columns" => style.set_grid_template_columns(parse_track_list(val)),
        "grid-template-rows" => style.set_grid_template_rows(parse_track_list(val)),
        "grid-auto-columns" => style.set_grid_auto_columns(parse_track_list(val)),
        "grid-auto-rows" => style.set_grid_auto_rows(parse_track_list(val)),
        "grid-auto-flow" => style.set_grid_auto_flow(grid_auto_flow_from(val)),
        "justify-items" => style.set_justify_items(self_alignment_from(val)),
        "align-content" => style.set_align_content(justify_content_from_css(val)),
        _ => return false,
    }
    true
}

/// The auto-placement flow a serialized `grid-auto-flow` names, `Row` for anything else.
fn grid_auto_flow_from(val: &str) -> GridAutoFlow {
    match val {
        "column" => GridAutoFlow::Column,
        "row dense" | "dense row" => GridAutoFlow::RowDense,
        "column dense" | "dense column" => GridAutoFlow::ColumnDense,
        _ => GridAutoFlow::Row,
    }
}

/// The alignment a whole `justify-items`/`justify-self` keyword names, `Start` for any other.
fn self_alignment_from(val: &str) -> AlignItems {
    match val {
        "center" => AlignItems::Center,
        "end" | "flex-end" => AlignItems::End,
        "stretch" => AlignItems::Stretch,
        _ => AlignItems::Start,
    }
}

pub(crate) fn apply_grid_item_properties(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    let Ok(full) = prop.to_css_string(false, PrinterOptions::default()) else {
        return false;
    };
    let (name, val) = split_declaration(&full);
    match name {
        "grid-column" => style.set_grid_column(parse_line_placement(val)),
        "grid-column-start" => style.set_grid_column(with_start(style.grid_column(), val)),
        "grid-column-end" => style.set_grid_column(with_end(style.grid_column(), val)),
        "grid-row" => style.set_grid_row(parse_line_placement(val)),
        "grid-row-start" => style.set_grid_row(with_start(style.grid_row(), val)),
        "grid-row-end" => style.set_grid_row(with_end(style.grid_row(), val)),
        "justify-self" => style.set_justify_self(self_alignment_from(val)),
        _ => return false,
    }
    true
}

/// The grid line ends a rule's raw declarations declare.
#[must_use]
pub(super) fn detect_grid_ends(props: &[Property<'_>]) -> GridEnds {
    let mut ends = GridEnds::default();
    for prop in props {
        declare_grid_end(&mut ends, prop);
    }
    ends
}

fn declare_grid_end(ends: &mut GridEnds, prop: &Property<'_>) {
    let Ok(full) = prop.to_css_string(false, PrinterOptions::default()) else {
        return;
    };
    let (name, val) = split_declaration(&full);
    if name.starts_with("grid-column") || name.starts_with("grid-row") {
        ends.declare(name, parse_line_placement(val));
    }
}

/// `current` (auto at both ends when undeclared) with its start replaced by `val`.
fn with_start(current: Option<&GridLinePlacement>, val: &str) -> GridLinePlacement {
    let start = parse_single_placement(val);
    let end = current
        .copied()
        .map_or(GridPlacement::Auto, GridLinePlacement::end);
    GridLinePlacement::new(start, end)
}

/// `current` (auto at both ends when undeclared) with its end replaced by `val`.
fn with_end(current: Option<&GridLinePlacement>, val: &str) -> GridLinePlacement {
    let end = parse_single_placement(val);
    let start = current
        .copied()
        .map_or(GridPlacement::Auto, GridLinePlacement::start);
    GridLinePlacement::new(start, end)
}
