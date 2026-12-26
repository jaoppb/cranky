//! Wrapping a text at a width and cutting it at a line limit, the one way both the canvas and
//! the measurer do it, so a box is as tall as the lines drawn in it.
use super::glyph::{ShapingBox, ShapingFont};
use crate::ports::text::LineLimit;
use cosmic_text::{Buffer, FontSystem};
use cranky_primitives::geometry::{LogicalPx, Scale};

/// What ends the last line of a text that was cut.
const ELLIPSIS: char = '\u{2026}';

/// Room for the rounding of a width taken to logical pixels and back, in physical pixels.
const WIDTH_SLACK: f32 = 0.01;

/// Shapes wrapping texts in one font at one width.
pub(super) struct Wrapper<'a> {
    font: &'a ShapingFont<'a>,
    font_system: &'a mut FontSystem,
    width: Option<f32>,
}

impl<'a> Wrapper<'a> {
    /// A wrapper in `font` with no width, so only newlines break a text.
    pub(super) const fn new(font: &'a ShapingFont<'a>, font_system: &'a mut FontSystem) -> Self {
        Self {
            font,
            font_system,
            width: None,
        }
    }

    /// Wraps at `width` logical pixels, when given, on an output of `scale`.
    pub(super) fn within(mut self, width: Option<u32>, scale: Scale) -> Self {
        self.width = width.map(|logical| {
            let logical = f32::from(u16::try_from(logical).unwrap_or(u16::MAX));
            LogicalPx::new(logical).apply_scale(scale).value() + WIDTH_SLACK
        });
        self
    }

    /// `text` wrapped, and cut to the lines `limit` keeps with an ellipsis ending the last one.
    pub(super) fn shape(&mut self, text: &str, limit: LineLimit) -> Buffer {
        let buffer = self.lines(text);
        let LineLimit::Lines(most) = limit else {
            return buffer;
        };
        kept_text(&buffer, most.get()).map_or(buffer, |kept| self.cut(kept, most.get()))
    }

    /// `kept` with an ellipsis, shortened by a character at a time until it takes `most` lines.
    fn cut(&mut self, mut kept: String, most: usize) -> Buffer {
        let mut buffer = self.ellipsized(&kept);
        while buffer.layout_runs().count() > most && kept.pop().is_some() {
            buffer = self.ellipsized(&kept);
        }
        buffer
    }

    fn ellipsized(&mut self, kept: &str) -> Buffer {
        let mut candidate = kept.trim_end_matches([' ', '\t']).to_string();
        candidate.push(ELLIPSIS);
        self.lines(&candidate)
    }

    fn lines(&mut self, text: &str) -> Buffer {
        self.font
            .shape_within(self.font_system, &ShapingBox::new(text, self.width))
    }
}

/// The text of `buffer` up to the end of its line number `most`, or `None` when it has no line
/// after that one.
fn kept_text(buffer: &Buffer, most: usize) -> Option<String> {
    let mut runs = buffer.layout_runs();
    let last = runs.nth(most.saturating_sub(1))?;
    runs.next()?;
    let end = last.glyphs.iter().map(|glyph| glyph.end).max().unwrap_or(0);
    let mut kept: String = buffer
        .lines
        .iter()
        .take(last.line_i)
        .flat_map(|line| [line.text(), "\n"])
        .collect();
    kept.push_str(buffer.lines.get(last.line_i)?.text().get(..end)?);
    Some(kept)
}
