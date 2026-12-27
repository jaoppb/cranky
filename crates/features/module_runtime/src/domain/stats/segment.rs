//! The nine named parts of a render pass that are measured.

/// A part of a render pass: the four stages and the five children whose time lies inside one of
/// them. A child's time is always inside its parent's total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Segment {
    /// The script's `render()` call.
    Script,
    /// Comparing the new tree with the last one and the inputs of the last layout.
    Diff,
    /// Styling and laying out the bar tree and the floating content.
    Layout,
    /// Image sources and style resolution of the bar tree.
    LayoutStyles,
    /// The engine laying out the bar tree.
    LayoutTree,
    /// Styling and layout of popup, panel and tooltip content.
    LayoutFloating,
    /// Painting into a buffer.
    Paint,
    /// Painting the module's own buffer.
    PaintBar,
    /// Painting popup, panel or tooltip content.
    PaintFloating,
}

impl Segment {
    /// Every segment, in the fixed order of the declaration; a segment sits at its own index.
    pub const ALL: [Self; 9] = [
        Self::Script,
        Self::Diff,
        Self::Layout,
        Self::LayoutStyles,
        Self::LayoutTree,
        Self::LayoutFloating,
        Self::Paint,
        Self::PaintBar,
        Self::PaintFloating,
    ];

    /// The dotted name readers print: `script`, `layout.styles`, `paint.floating`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Script => "script",
            Self::Diff => "diff",
            Self::Layout => "layout",
            Self::LayoutStyles => "layout.styles",
            Self::LayoutTree => "layout.tree",
            Self::LayoutFloating => "layout.floating",
            Self::Paint => "paint",
            Self::PaintBar => "paint.bar",
            Self::PaintFloating => "paint.floating",
        }
    }

    /// [`Segment::name`], and the second name the segment has while a bar is being renamed a
    /// surface: `paint.bar` is also `paint.surface`.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        let renamed = matches!(self, Self::PaintBar).then_some("paint.surface");
        std::iter::once(self.name()).chain(renamed)
    }

    /// The stage this segment is a child of, `None` for a stage.
    #[must_use]
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::LayoutStyles | Self::LayoutTree | Self::LayoutFloating => Some(Self::Layout),
            Self::PaintBar | Self::PaintFloating => Some(Self::Paint),
            Self::Script | Self::Diff | Self::Layout | Self::Paint => None,
        }
    }

    /// Where the segment is kept in an array that holds one value per segment.
    pub(super) const fn index(self) -> usize {
        match self {
            Self::Script => 0,
            Self::Diff => 1,
            Self::Layout => 2,
            Self::LayoutStyles => 3,
            Self::LayoutTree => 4,
            Self::LayoutFloating => 5,
            Self::Paint => 6,
            Self::PaintBar => 7,
            Self::PaintFloating => 8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_lists_every_segment_at_its_own_index() {
        for (position, segment) in Segment::ALL.into_iter().enumerate() {
            assert_eq!(segment.index(), position, "{}", segment.name());
        }
    }

    #[test]
    fn test_names_are_the_dotted_keys() {
        let names: Vec<_> = Segment::ALL.into_iter().map(Segment::name).collect();
        assert_eq!(
            names,
            [
                "script",
                "diff",
                "layout",
                "layout.styles",
                "layout.tree",
                "layout.floating",
                "paint",
                "paint.bar",
                "paint.floating"
            ]
        );
    }

    #[test]
    fn test_only_the_paint_of_the_surface_has_a_second_name() {
        let renamed: Vec<_> = Segment::ALL
            .into_iter()
            .filter(|segment| segment.names().count() > 1)
            .flat_map(Segment::names)
            .collect();
        assert_eq!(renamed, ["paint.bar", "paint.surface"]);
    }

    #[test]
    fn test_a_child_names_the_stage_its_dotted_name_starts_with() {
        for segment in Segment::ALL {
            let expected = segment.name().split_once('.').map(|(stage, _)| stage);
            assert_eq!(segment.parent().map(Segment::name), expected);
        }
    }
}
