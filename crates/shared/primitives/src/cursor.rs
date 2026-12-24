//! The pointer cursor shapes a style sheet or the runtime can ask for.

/// A pointer cursor: every keyword of the CSS `cursor` property but `auto`, which is not a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorShape {
    /// No pointer at all, the CSS `none`.
    Hidden,
    /// The plain arrow.
    Default,
    /// A context menu is available.
    ContextMenu,
    /// Help is available.
    Help,
    /// The hand over something clickable.
    Pointer,
    /// Busy in the background.
    Progress,
    /// Busy.
    Wait,
    /// Cells can be selected.
    Cell,
    /// A crosshair.
    Crosshair,
    /// Text can be selected.
    Text,
    /// Vertical text can be selected.
    VerticalText,
    /// A link or shortcut is made by dropping.
    Alias,
    /// A copy is made by dropping.
    Copy,
    /// Something can be moved.
    Move,
    /// Nothing can be dropped here.
    NoDrop,
    /// The action is not allowed.
    NotAllowed,
    /// Something can be grabbed.
    Grab,
    /// Something is being dragged.
    Grabbing,
    /// Resize the east edge.
    EResize,
    /// Resize the north edge.
    NResize,
    /// Resize the north-east corner.
    NeResize,
    /// Resize the north-west corner.
    NwResize,
    /// Resize the south edge.
    SResize,
    /// Resize the south-east corner.
    SeResize,
    /// Resize the south-west corner.
    SwResize,
    /// Resize the west edge.
    WResize,
    /// Resize horizontally.
    EwResize,
    /// Resize vertically.
    NsResize,
    /// Resize along the north-east to south-west diagonal.
    NeswResize,
    /// Resize along the north-west to south-east diagonal.
    NwseResize,
    /// Resize a column.
    ColResize,
    /// Resize a row.
    RowResize,
    /// Scroll in any direction.
    AllScroll,
    /// Zoom in.
    ZoomIn,
    /// Zoom out.
    ZoomOut,
}

/// Each CSS keyword with the shape it names.
const KEYWORDS: [(&str, CursorShape); 35] = [
    ("none", CursorShape::Hidden),
    ("default", CursorShape::Default),
    ("context-menu", CursorShape::ContextMenu),
    ("help", CursorShape::Help),
    ("pointer", CursorShape::Pointer),
    ("progress", CursorShape::Progress),
    ("wait", CursorShape::Wait),
    ("cell", CursorShape::Cell),
    ("crosshair", CursorShape::Crosshair),
    ("text", CursorShape::Text),
    ("vertical-text", CursorShape::VerticalText),
    ("alias", CursorShape::Alias),
    ("copy", CursorShape::Copy),
    ("move", CursorShape::Move),
    ("no-drop", CursorShape::NoDrop),
    ("not-allowed", CursorShape::NotAllowed),
    ("grab", CursorShape::Grab),
    ("grabbing", CursorShape::Grabbing),
    ("e-resize", CursorShape::EResize),
    ("n-resize", CursorShape::NResize),
    ("ne-resize", CursorShape::NeResize),
    ("nw-resize", CursorShape::NwResize),
    ("s-resize", CursorShape::SResize),
    ("se-resize", CursorShape::SeResize),
    ("sw-resize", CursorShape::SwResize),
    ("w-resize", CursorShape::WResize),
    ("ew-resize", CursorShape::EwResize),
    ("ns-resize", CursorShape::NsResize),
    ("nesw-resize", CursorShape::NeswResize),
    ("nwse-resize", CursorShape::NwseResize),
    ("col-resize", CursorShape::ColResize),
    ("row-resize", CursorShape::RowResize),
    ("all-scroll", CursorShape::AllScroll),
    ("zoom-in", CursorShape::ZoomIn),
    ("zoom-out", CursorShape::ZoomOut),
];

impl CursorShape {
    /// The shape the CSS keyword `keyword` names, ignoring case and surrounding space.
    #[must_use]
    pub fn from_keyword(keyword: &str) -> Option<Self> {
        let keyword = keyword.trim();
        KEYWORDS
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(keyword))
            .map(|(_, shape)| *shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_keyword_reads_as_its_own_shape_in_any_case() {
        for (name, shape) in KEYWORDS {
            let written = format!(" {} ", name.to_uppercase());
            assert_eq!(CursorShape::from_keyword(&written), Some(shape));
        }
        let distinct: std::collections::HashSet<_> =
            KEYWORDS.iter().map(|(_, shape)| *shape).collect();
        assert_eq!(distinct.len(), KEYWORDS.len());
    }

    #[test]
    fn auto_and_unknown_words_name_no_shape() {
        assert_eq!(CursorShape::from_keyword("auto"), None);
        assert_eq!(CursorShape::from_keyword("hand"), None);
    }
}
