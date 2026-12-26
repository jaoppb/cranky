//! Wrapping and the line limit, as the measurer sizes them and the canvas draws them.
use super::target;
use crate::adapters::tiny_skia::canvas::{FontCache, TinySkiaCosmicCanvas};
use crate::adapters::tiny_skia::glyph::{ShapingBox, ShapingFont};
use crate::adapters::tiny_skia::measurer::CosmicTextMeasurer;
use crate::adapters::tiny_skia::wrap::Wrapper;
use crate::ports::canvas::Canvas;
use crate::ports::text::{
    Font, LineLimit, TextFont, TextMeasurer, TextPlacement, TextRun, WrappedText,
};
use cosmic_text::{Buffer, FontSystem};
use cranky_config::domain::{FontFamily, FontSize};
use cranky_primitives::color::{Color, DrawingColor};
use cranky_primitives::geometry::{Position, Scale, Size};
use cranky_primitives::{TextAlign, TextAlignment};
use std::num::NonZeroUsize;
use tiny_skia::Pixmap;

const PARAGRAPH: &str = "the quick brown fox jumps over the lazy dog and runs away";

fn font() -> Font {
    Font::new(
        FontFamily::new("sans-serif".to_string()),
        FontSize::new(14.0),
    )
}

fn lines(most: usize) -> LineLimit {
    LineLimit::Lines(NonZeroUsize::new(most).unwrap())
}

/// The text of each line `text` wraps into at `width` logical pixels, keeping `limit`.
fn wrapped(scale: f32, text: &str, (width, limit): (u32, LineLimit)) -> Vec<String> {
    let mut font_system = FontSystem::new();
    let default = font();
    let shaping = ShapingFont::resolve(TextFont::default(), &default, Scale::new(scale));
    let buffer = Wrapper::new(&shaping, &mut font_system)
        .within(Some(width), Scale::new(scale))
        .shape(text, limit);
    line_texts(&buffer)
}

fn line_texts(buffer: &Buffer) -> Vec<String> {
    buffer
        .layout_runs()
        .map(|run| {
            let start = run.glyphs.iter().map(|glyph| glyph.start).min();
            let end = run.glyphs.iter().map(|glyph| glyph.end).max();
            start
                .zip(end)
                .and_then(|(start, end)| run.text.get(start..end))
                .unwrap_or_default()
                .trim_end()
                .to_string()
        })
        .collect()
}

fn measured(scale: f32, text: &str, (width, limit): (Option<u32>, LineLimit)) -> Size {
    let mut font_system = FontSystem::new();
    let mut measurer = CosmicTextMeasurer::new(&mut font_system, Scale::new(scale), font());
    measurer.measure_wrapped(WrappedText::new(text, TextFont::default(), limit), width)
}

#[test]
fn a_paragraph_wraps_between_words_within_the_width() {
    let found = wrapped(1.0, PARAGRAPH, (120, LineLimit::Unlimited));

    assert!(found.len() > 2, "{found:?}");
    assert_eq!(found.join(" "), PARAGRAPH);
    let size = measured(1.0, PARAGRAPH, (Some(120), LineLimit::Unlimited));
    assert!(size.width() <= 120);
    assert_eq!(size.height(), 14 * u32::try_from(found.len()).unwrap());
}

#[test]
fn a_word_wider_than_the_line_and_a_text_with_no_spaces_break_between_characters() {
    for text in [
        "https://example.org/a/very/long/path/with/no/break/at/all",
        "see abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz now",
    ] {
        let found = wrapped(1.0, text, (90, LineLimit::Unlimited));

        assert!(found.len() > 2, "{found:?}");
        assert_eq!(found.concat().replace(' ', ""), text.replace(' ', ""));
        assert!(measured(1.0, text, (Some(90), LineLimit::Unlimited)).width() <= 90);
    }
}

#[test]
fn own_newlines_break_lines_blank_ones_included() {
    let found = wrapped(1.0, "one\n\ntwo", (200, LineLimit::Unlimited));

    assert_eq!(found, ["one", "", "two"]);
    assert_eq!(
        measured(1.0, "one\n\ntwo", (None, LineLimit::Unlimited)).height(),
        42
    );
}

#[test]
fn the_limit_counts_every_line_and_marks_the_cut() {
    assert_eq!(
        wrapped(1.0, "one\ntwo\nthree", (200, lines(2))),
        ["one", "two\u{2026}"]
    );
    let found = wrapped(1.0, PARAGRAPH, (120, lines(2)));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.last().unwrap().ends_with('\u{2026}'), "{found:?}");
    assert_eq!(measured(1.0, PARAGRAPH, (Some(120), lines(2))).height(), 28);
}

#[test]
fn the_cut_of_an_unbroken_text_still_fits_the_limit() {
    let text = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz";
    let found = wrapped(1.0, text, (60, lines(2)));

    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.last().unwrap().ends_with('\u{2026}'), "{found:?}");
}

#[test]
fn a_text_within_the_limit_is_left_as_it_is() {
    assert_eq!(wrapped(1.0, "one\ntwo", (200, lines(2))), ["one", "two"]);
}

#[test]
fn with_no_width_only_newlines_break_and_the_box_is_as_wide_as_without_wrapping() {
    let mut font_system = FontSystem::new();
    let mut measurer = CosmicTextMeasurer::new(&mut font_system, Scale::new(1.0), font());
    let plain = measurer.measure(PARAGRAPH, TextFont::default());

    assert_eq!(
        measured(1.0, PARAGRAPH, (None, LineLimit::Unlimited)),
        plain
    );
}

#[test]
fn the_box_measured_without_a_width_wraps_into_the_same_lines_at_its_own_width() {
    for scale in [1.0, 1.25, 1.5, 1.75] {
        for text in [PARAGRAPH, "short", "a\nlonger second line"] {
            let size = measured(scale, text, (None, LineLimit::Unlimited));
            let found = wrapped(scale, text, (size.width(), LineLimit::Unlimited));
            assert_eq!(found.len(), text.lines().count(), "{scale} {found:?}");
        }
    }
}

/// The lowest inked row, in physical pixels, of `text` drawn wrapping in a box `width` wide.
fn lowest_ink(scale: f32, width: u32, limit: LineLimit) -> u32 {
    let mut pixmap = Pixmap::new(600, 600).unwrap();
    let mut fonts = FontCache::new();
    let mut canvas = TinySkiaCosmicCanvas::new(target(&mut pixmap, scale), &mut fonts, font());
    let white = DrawingColor::Solid(Color::rgb(255, 255, 255));
    canvas.draw_text(
        TextRun::new(PARAGRAPH, TextFont::default(), white).wrapped(limit),
        TextPlacement::new(
            Position::new(0, 0),
            TextAlignment::new(TextAlign::Left, width),
        ),
    );
    (0..600)
        .rev()
        .find(|&y| (0..600).any(|x| pixmap.pixel(x, y).is_some_and(|pixel| pixel.alpha() > 0)))
        .unwrap()
}

#[test]
fn the_lines_drawn_are_the_lines_measured_at_whole_and_fractional_scales() {
    for scale in [1.0_f32, 1.5] {
        for limit in [LineLimit::Unlimited, lines(3)] {
            let size = measured(scale, PARAGRAPH, (Some(110), limit));
            let bottom = f64::from(size.height()) * f64::from(scale);
            let ink = f64::from(lowest_ink(scale, 110, limit));
            let line = 14.0 * f64::from(scale);
            // A descender of the last line may reach a little under it: lines are one font size
            // high.
            assert!(
                ink < bottom + line / 4.0,
                "ink {ink} under the box {bottom}"
            );
            assert!(
                ink > bottom - line,
                "ink {ink} leaves a line of {bottom} empty"
            );
        }
    }
}

#[test]
fn a_wrapping_text_aligns_each_line_on_its_own() {
    let mut font_system = FontSystem::new();
    let default = font();
    let shaping = ShapingFont::resolve(TextFont::default(), &default, Scale::new(1.0));
    let widths: Vec<f32> = shaping
        .shape_within(&mut font_system, &ShapingBox::new("MMMMMMMM\ni", None))
        .layout_runs()
        .map(|run| run.line_w)
        .collect();
    assert!(widths[0] > widths[1] * 4.0);

    let mut pixmap = Pixmap::new(200, 60).unwrap();
    let mut fonts = FontCache::new();
    let mut canvas = TinySkiaCosmicCanvas::new(target(&mut pixmap, 1.0), &mut fonts, font());
    let white = DrawingColor::Solid(Color::rgb(255, 255, 255));
    canvas.draw_text(
        TextRun::new("MMMMMMMM\ni", TextFont::default(), white).wrapped(LineLimit::Unlimited),
        TextPlacement::new(
            Position::new(0, 0),
            TextAlignment::new(TextAlign::Right, 200),
        ),
    );
    let first_ink_of_second_line = (0..200)
        .find(|&x| (16..30).any(|y| pixmap.pixel(x, y).is_some_and(|pixel| pixel.alpha() > 0)))
        .unwrap();
    assert!(first_ink_of_second_line > 180, "{first_ink_of_second_line}");
}
