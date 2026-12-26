//! The text a canvas draws, and the fonts it is shaped in.
//!
//! A run of text in a font and color and where it goes, the default font text is shaped with,
//! and the port that measures text.
use cranky_config::domain::{FontFamily, FontSize, FontWeight};
use cranky_primitives::ModuleKey;
use cranky_primitives::TextAlignment;
use cranky_primitives::color::DrawingColor;
use cranky_primitives::geometry::{Position, Size};
use std::num::NonZeroUsize;

/// How many lines a wrapping text keeps; a text with more ends its last one with an ellipsis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineLimit {
    /// Every line is kept.
    Unlimited,
    /// At most this many lines, the text's own newlines counted.
    Lines(NonZeroUsize),
}

/// A text that wraps at the width it is given, as a measurer takes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WrappedText<'a> {
    text: &'a str,
    font: TextFont<'a>,
    limit: LineLimit,
}

impl<'a> WrappedText<'a> {
    /// `text` in `font`, keeping the lines `limit` allows.
    #[must_use]
    pub const fn new(text: &'a str, font: TextFont<'a>, limit: LineLimit) -> Self {
        Self { text, font, limit }
    }

    /// The whole text, before any wrapping or cut.
    #[must_use]
    pub const fn text(&self) -> &'a str {
        self.text
    }

    /// The font it is shaped in.
    #[must_use]
    pub const fn font(&self) -> TextFont<'a> {
        self.font
    }

    /// The lines it keeps.
    #[must_use]
    pub const fn limit(&self) -> LineLimit {
        self.limit
    }
}

/// The font a text's style asks for; a part it leaves `None` falls back to the canvas default.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextFont<'a> {
    family: Option<&'a FontFamily>,
    size: Option<FontSize>,
    weight: Option<FontWeight>,
}

impl<'a> TextFont<'a> {
    /// Asks for `family` and `size`, each when given.
    #[must_use]
    pub const fn new(family: Option<&'a FontFamily>, size: Option<FontSize>) -> Self {
        Self {
            family,
            size,
            weight: None,
        }
    }

    /// Asks for `weight` too, when given.
    #[must_use]
    pub const fn with_weight(mut self, weight: Option<FontWeight>) -> Self {
        self.weight = weight;
        self
    }

    /// The family the text asks for, or `None` for the canvas default.
    #[must_use]
    pub const fn family(&self) -> Option<&'a FontFamily> {
        self.family
    }

    /// The weight the text asks for, or `None` for [`FontWeight::NORMAL`].
    #[must_use]
    pub const fn weight(&self) -> Option<FontWeight> {
        self.weight
    }

    /// The size the text asks for, or `None` for the canvas default.
    #[must_use]
    pub const fn size(&self) -> Option<FontSize> {
        self.size
    }
}

/// A run of text to draw: the string, its font and its color.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun<'a> {
    text: &'a str,
    font: TextFont<'a>,
    color: DrawingColor,
    wrap: Option<LineLimit>,
}

impl<'a> TextRun<'a> {
    /// `text` in `font` and `color`.
    #[must_use]
    pub const fn new(text: &'a str, font: TextFont<'a>, color: DrawingColor) -> Self {
        Self {
            text,
            font,
            color,
            wrap: None,
        }
    }

    /// Wraps the text at the width it aligns within, keeping the lines `limit` allows.
    #[must_use]
    pub const fn wrapped(mut self, limit: LineLimit) -> Self {
        self.wrap = Some(limit);
        self
    }

    #[must_use]
    pub(crate) const fn wrap(&self) -> Option<LineLimit> {
        self.wrap
    }

    #[must_use]
    pub(crate) const fn text(&self) -> &'a str {
        self.text
    }

    #[must_use]
    pub(crate) const fn font(&self) -> TextFont<'a> {
        self.font
    }

    #[must_use]
    pub(crate) const fn color(&self) -> &DrawingColor {
        &self.color
    }
}

/// Where a text run goes: the origin of its box, and how it aligns within the box's width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPlacement {
    origin: Position,
    alignment: TextAlignment,
}

impl TextPlacement {
    /// A box at `origin`, the text shifted in it per `alignment`.
    #[must_use]
    pub const fn new(origin: Position, alignment: TextAlignment) -> Self {
        Self { origin, alignment }
    }

    #[must_use]
    pub(crate) const fn origin(&self) -> Position {
        self.origin
    }

    #[must_use]
    pub(crate) const fn alignment(&self) -> TextAlignment {
        self.alignment
    }
}

/// The font text is shaped with when its style names none: a family and a size in logical
/// pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    family: cranky_config::domain::FontFamily,
    size: cranky_config::domain::FontSize,
}

impl Font {
    /// Pairs a family with a size.
    #[must_use]
    pub const fn new(
        family: cranky_config::domain::FontFamily,
        size: cranky_config::domain::FontSize,
    ) -> Self {
        Self { family, size }
    }

    /// The font every render pass falls back to when a node's style names none: the system's
    /// default family at 14 logical pixels, shared so layout, painting and floating content
    /// always measure the same text the same way.
    #[must_use]
    pub const fn fallback() -> Self {
        Self::new(
            cranky_config::domain::FontFamily::new(String::new()),
            cranky_config::domain::FontSize::new(14.0),
        )
    }

    #[must_use]
    pub(crate) const fn family(&self) -> &cranky_config::domain::FontFamily {
        &self.family
    }

    #[must_use]
    pub(crate) const fn size(&self) -> cranky_config::domain::FontSize {
        self.size
    }
}

/// Supplies the intrinsic sizes of leaves the layout engine cannot size itself: text runs and
/// embedded child modules.
pub trait TextMeasurer: Send + Sync {
    /// Size in logical pixels of `text` set in `font`, each part of it the measurer's default
    /// when `None`.
    fn measure(&mut self, text: &str, font: TextFont<'_>) -> Size;
    /// Size in logical pixels of `text` wrapped at `width` logical pixels; with no `width` only
    /// its own newlines break it. A measurer that shapes nothing keeps this answer, the size of
    /// the unwrapped text.
    fn measure_wrapped(&mut self, text: WrappedText<'_>, width: Option<u32>) -> Size {
        let _ = width;
        self.measure(text.text(), text.font())
    }
    /// Last size the embedded module `key` reported, or `None` when it has not reported one yet.
    fn measure_module(&self, _key: &ModuleKey) -> Option<Size> {
        None
    }
}
