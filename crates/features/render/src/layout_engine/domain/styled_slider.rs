//! What a slider carries past a progress bar: its range and call, and the resolved style of the
//! two parts a style sheet reaches with `::fill` and `::handle`.
use crate::styling::domain::ComputedStyle;
use crate::vdom::domain::SliderSpec;

/// A slider's range and call, with the style of its fill and of its handle; the track is the style
/// of the node itself.
#[derive(Debug, Clone, PartialEq)]
pub struct StyledSlider {
    spec: SliderSpec,
    fill: ComputedStyle,
    handle: ComputedStyle,
}

impl StyledSlider {
    /// A slider described by `spec` whose fill and handle are styled `fill` and `handle`.
    #[must_use]
    pub const fn new(spec: SliderSpec, fill: ComputedStyle, handle: ComputedStyle) -> Self {
        Self { spec, fill, handle }
    }

    /// The range and the call of the slider.
    #[must_use]
    pub const fn spec(&self) -> &SliderSpec {
        &self.spec
    }

    /// The style of the filled part of the track.
    #[must_use]
    pub const fn fill(&self) -> &ComputedStyle {
        &self.fill
    }

    /// The style of the handle.
    #[must_use]
    pub const fn handle(&self) -> &ComputedStyle {
        &self.handle
    }
}
