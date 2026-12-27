//! The two sizes of a bar that are only known at runtime: how thick an `auto` bar is, from what
//! its content measured, and how long a percentage bar is, from the size of its output. Worked
//! out from the bar's config and those two inputs alone, so every case is testable without a
//! compositor.
use cranky_config::domain::{BarConfig, Edge, Extent};
use cranky_primitives::Orientation;
use cranky_primitives::geometry::Size;

/// Which way a bar runs.
pub(super) enum Axis {
    /// Along the top or bottom edge.
    Horizontal,
    /// Along the left or right edge.
    Vertical,
}

/// The axis `edge` runs along.
pub(super) const fn edge_axis(edge: Edge) -> Axis {
    match edge {
        Edge::Top | Edge::Bottom => Axis::Horizontal,
        Edge::Left | Edge::Right => Axis::Vertical,
    }
}

/// `value` rounded to the nearest whole pixel.
pub(super) fn rounded(value: f64) -> i32 {
    format!("{value:.0}").parse().unwrap_or(0)
}

/// Whether `bar` asks for a size that is only known at runtime, which a resize loop can feed.
pub(super) fn is_runtime_sized(bar: &BarConfig) -> bool {
    let extents = bar.placement().extents();
    [extents.width(), extents.height()]
        .iter()
        .any(|extent| matches!(extent, Extent::Auto | Extent::Percent(_)))
}

/// What a bar's size depends on at runtime: the thickness its content measured and the logical
/// size of its output, each unknown until it is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BarSizing {
    measured_thickness: Option<u32>,
    output: Option<Size>,
}

impl BarSizing {
    /// The sizing of a bar whose content measured `measured_thickness` across its edge on an
    /// output `output` logical pixels large.
    pub(super) const fn new(measured_thickness: Option<u32>, output: Option<Size>) -> Self {
        Self {
            measured_thickness,
            output,
        }
    }

    /// This sizing as it is before anything is measured: the same output, no thickness.
    pub(super) const fn unmeasured(&self) -> Self {
        Self::new(None, self.output)
    }

    /// The logical pixels `bar` is thick: its size across the edge it runs along.
    pub(super) fn thickness(&self, bar: &BarConfig) -> u32 {
        match bar.placement().orientation() {
            Orientation::Horizontal => self.height(bar),
            Orientation::Vertical => self.width(bar),
        }
    }

    /// The logical pixels `bar` is wide, or 0 to let the compositor fill the output.
    pub(super) fn width(&self, bar: &BarConfig) -> u32 {
        let margin = bar.margin();
        let margins = margin.left().value().saturating_add(margin.right().value());
        let output = self.output.map(|size| size.width());
        self.extent(bar.placement().extents().width(), (output, margins))
    }

    /// The logical pixels `bar` is high, or 0 to let the compositor fill the output.
    pub(super) fn height(&self, bar: &BarConfig) -> u32 {
        let margin = bar.margin();
        let margins = margin.top().value().saturating_add(margin.bottom().value());
        let output = self.output.map(|size| size.height());
        self.extent(bar.placement().extents().height(), (output, margins))
    }

    /// The pixels `extent` is on an axis of an output `output` long with `margins` on it, kept
    /// between 1 pixel and the output's extent. `auto` is what the content measured, the default
    /// thickness until it did; a percentage is that share of the output less the margins,
    /// rounded, and fills while the output's size is unknown.
    fn extent(&self, extent: Extent, (output, margins): (Option<u32>, i32)) -> u32 {
        match extent {
            Extent::Fill | Extent::Pixels(0) => 0,
            Extent::Pixels(pixels) => clamped(pixels, output),
            Extent::Auto => {
                let wanted = self
                    .measured_thickness
                    .unwrap_or_else(|| BarConfig::default().height().value());
                clamped(wanted, output)
            }
            Extent::Percent(percent) => output.map_or(0, |extent| {
                let share = rounded(f64::from(percent) * f64::from(extent) / 100.0);
                let length = u32::try_from(share.saturating_sub(margins)).unwrap_or(0);
                clamped(length, Some(extent))
            }),
        }
    }
}

/// `value` kept between 1 and `limit`, so a surface is never empty and never past its output.
fn clamped(value: u32, limit: Option<u32>) -> u32 {
    value.max(1).min(limit.unwrap_or(u32::MAX).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::{
        AxisMargins, BarLength, BarName, BarSize, MarginConfig, MarginOffset,
    };

    /// The logical pixels `bar` is long along its edge.
    fn length_of(sizing: &BarSizing, bar: &BarConfig) -> u32 {
        match bar.placement().orientation() {
            Orientation::Horizontal => sizing.width(bar),
            Orientation::Vertical => sizing.height(bar),
        }
    }

    const OUTPUT: Size = Size::new(1920, 1080);

    fn bar(edge: Edge) -> BarConfig {
        BarConfig::named(BarName::main()).with_edge(edge)
    }

    fn known(measured: Option<u32>) -> BarSizing {
        BarSizing::new(measured, Some(OUTPUT))
    }

    /// An `auto` bar takes what its content measured, on either axis of the output.
    #[test]
    fn auto_thickness_is_the_measured_one() {
        let auto = bar(Edge::Top).with_size(BarSize::Auto);
        assert_eq!(known(Some(42)).thickness(&auto), 42);
        let vertical = bar(Edge::Left).with_size(BarSize::Auto);
        assert_eq!(known(Some(64)).thickness(&vertical), 64);
    }

    /// Until its content is measured an `auto` bar is as thick as the default.
    #[test]
    fn auto_thickness_before_a_measure_is_the_default() {
        let auto = bar(Edge::Top).with_size(BarSize::Auto);
        assert_eq!(BarSizing::unknown().thickness(&auto), 30);
    }

    /// An empty root measures 0, which still leaves a pixel so the surface stays mapped.
    #[test]
    fn thickness_is_at_least_one_pixel() {
        let auto = bar(Edge::Top).with_size(BarSize::Auto);
        assert_eq!(known(Some(0)).thickness(&auto), 1);
        assert_eq!(
            BarSizing::unknown().thickness(&auto.with_size(BarSize::Pixels(1))),
            1
        );
    }

    /// A thickness past the output is cut to the output's extent across the edge.
    #[test]
    fn thickness_is_at_most_the_output_across_the_edge() {
        let auto = bar(Edge::Top).with_size(BarSize::Auto);
        assert_eq!(known(Some(5000)).thickness(&auto), 1080);
        let vertical = bar(Edge::Right).with_size(BarSize::Auto);
        assert_eq!(known(Some(5000)).thickness(&vertical), 1920);
    }

    /// A percentage is that share of the output's extent along the edge, on both axes.
    #[test]
    fn percent_length_is_a_share_of_the_extent_along_the_edge() {
        let horizontal = bar(Edge::Top).with_length(BarLength::Percent(50.0));
        assert_eq!(length_of(&known(None), &horizontal), 960);
        let vertical = bar(Edge::Left).with_length(BarLength::Percent(50.0));
        assert_eq!(length_of(&known(None), &vertical), 540);
    }

    fn margined(edge: Edge, along: i32) -> BarConfig {
        let margin = MarginConfig::new(
            AxisMargins::new(MarginOffset::new(along), MarginOffset::new(along)),
            AxisMargins::new(MarginOffset::new(along), MarginOffset::new(along)),
        );
        bar(edge)
            .with_length(BarLength::Percent(100.0))
            .with_margin(margin)
    }

    /// The margins along the edge come off the share; `"100%"` then equals what `"fill"` shows.
    #[test]
    fn percent_length_leaves_the_margins() {
        assert_eq!(length_of(&known(None), &margined(Edge::Top, 8)), 1904);
        assert_eq!(length_of(&known(None), &margined(Edge::Left, 8)), 1064);
    }

    /// A share rounds to the nearest pixel and never leaves the output.
    #[test]
    fn percent_length_rounds_and_is_clamped() {
        let third = bar(Edge::Top).with_length(BarLength::Percent(33.3));
        assert_eq!(length_of(&known(None), &third), 639);
        let over = margined(Edge::Top, -50);
        assert_eq!(length_of(&known(None), &over), 1920);
        let swallowed = margined(Edge::Top, 2000);
        assert_eq!(length_of(&known(None), &swallowed), 1);
    }

    /// A percentage fills while the output's size is unknown, and a pixel length is kept.
    #[test]
    fn length_without_an_output_fills_or_keeps_pixels() {
        let percent = bar(Edge::Top).with_length(BarLength::Percent(50.0));
        assert_eq!(length_of(&BarSizing::unknown(), &percent), 0);
        let pixels = bar(Edge::Top).with_length(BarLength::Pixels(400));
        assert_eq!(length_of(&BarSizing::unknown(), &pixels), 400);
        assert_eq!(length_of(&known(None), &pixels), 400);
        let wide = bar(Edge::Top).with_length(BarLength::Pixels(4000));
        assert_eq!(length_of(&known(None), &wide), 1920);
        assert_eq!(length_of(&known(None), &bar(Edge::Top)), 0);
    }

    /// Only `auto` and percentage bars depend on something measured at runtime.
    #[test]
    fn runtime_sized_bars_are_auto_or_percent() {
        assert!(!is_runtime_sized(&bar(Edge::Top)));
        assert!(is_runtime_sized(&bar(Edge::Top).with_size(BarSize::Auto)));
        let percent = bar(Edge::Top).with_length(BarLength::Percent(80.0));
        assert!(is_runtime_sized(&percent));
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl BarSizing {
        /// A sizing that knows neither: `auto` takes the default thickness and a percentage fills.
        pub(in super::super) const fn unknown() -> Self {
            Self::new(None, None)
        }
    }
}
