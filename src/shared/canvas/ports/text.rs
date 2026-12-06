//! The text a canvas draws, and the fonts it is shaped in.
//!
//! A run of text in a font and color and where it goes, the default font text is shaped with,
//! and the port that measures text.
use crate::shared::config::domain::{FontFamily, FontSize};
use crate::shared::primitives::ModuleKey;
use crate::shared::primitives::TextAlignment;
use crate::shared::primitives::color::DrawingColor;
use crate::shared::primitives::geometry::{Position, Size};

/// The font a text's style asks for; a part it leaves `None` falls back to the canvas default.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextFont<'a> {
    family: Option<&'a FontFamily>,
    size: Option<FontSize>,
}

impl<'a> TextFont<'a> {
    /// Asks for `family` and `size`, each when given.
    #[must_use]
    pub const fn new(family: Option<&'a FontFamily>, size: Option<FontSize>) -> Self {
        Self { family, size }
    }

    #[must_use]
    pub(crate) const fn family(&self) -> Option<&'a FontFamily> {
        self.family
    }

    #[must_use]
    pub(crate) const fn size(&self) -> Option<FontSize> {
        self.size
    }
}

/// A run of text to draw: the string, its font and its color.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun<'a> {
    text: &'a str,
    font: TextFont<'a>,
    color: DrawingColor,
}

impl<'a> TextRun<'a> {
    /// `text` in `font` and `color`.
    #[must_use]
    pub const fn new(text: &'a str, font: TextFont<'a>, color: DrawingColor) -> Self {
        Self { text, font, color }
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
    family: crate::shared::config::domain::FontFamily,
    size: crate::shared::config::domain::FontSize,
}

impl Font {
    /// Pairs a family with a size.
    #[must_use]
    pub const fn new(
        family: crate::shared::config::domain::FontFamily,
        size: crate::shared::config::domain::FontSize,
    ) -> Self {
        Self { family, size }
    }

    /// The font every render pass falls back to when a node's style names none: the system's
    /// default family at 14 logical pixels, shared so layout, painting and floating content
    /// always measure the same text the same way.
    #[must_use]
    pub(crate) const fn fallback() -> Self {
        Self::new(
            crate::shared::config::domain::FontFamily::new(String::new()),
            crate::shared::config::domain::FontSize::new(14.0),
        )
    }

    #[must_use]
    pub(crate) const fn family(&self) -> &crate::shared::config::domain::FontFamily {
        &self.family
    }

    #[must_use]
    pub(crate) const fn size(&self) -> crate::shared::config::domain::FontSize {
        self.size
    }
}

/// Supplies the intrinsic sizes of leaves the layout engine cannot size itself: text runs and
/// embedded child modules.
pub trait TextMeasurer: Send + Sync {
    /// Size in logical pixels of `text` set in `font`, each part of it the measurer's default
    /// when `None`.
    fn measure(&mut self, text: &str, font: TextFont<'_>) -> Size;
    /// Last size the embedded module `key` reported, or `None` when it has not reported one yet.
    fn measure_module(&self, _key: &ModuleKey) -> Option<Size> {
        None
    }
}
