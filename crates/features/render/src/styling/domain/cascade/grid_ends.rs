//! The declared ends of `grid-column` and `grid-row`, kept apart so a longhand overrides one
//! end and leaves the other.
use super::super::computed_style::ComputedStyle;
use super::super::grid_types::{GridLinePlacement, GridPlacement};

/// The two ends of one grid axis, each `None` while nothing declares it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Ends {
    start: Option<GridPlacement>,
    end: Option<GridPlacement>,
}

impl Ends {
    fn merge_with(&mut self, later: Self) {
        self.start = later.start.or(self.start);
        self.end = later.end.or(self.end);
    }

    /// The line these ends place, an undeclared one being `auto`; `None` when neither is.
    fn line(self) -> Option<GridLinePlacement> {
        self.start.or(self.end)?;
        Some(GridLinePlacement::new(
            self.start.unwrap_or(GridPlacement::Auto),
            self.end.unwrap_or(GridPlacement::Auto),
        ))
    }
}

/// The declared grid line ends of an element.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct GridEnds {
    column: Ends,
    row: Ends,
}

impl GridEnds {
    /// Declares what `property` sets of `line`: both ends for a shorthand, one for a longhand,
    /// nothing for a name that is no grid line property.
    pub(crate) fn declare(&mut self, property: &str, line: GridLinePlacement) {
        match property {
            "grid-column" => self.column = both(line),
            "grid-column-start" => self.column.start = Some(line.start()),
            "grid-column-end" => self.column.end = Some(line.start()),
            "grid-row" => self.row = both(line),
            "grid-row-start" => self.row.start = Some(line.start()),
            "grid-row-end" => self.row.end = Some(line.start()),
            _ => {}
        }
    }

    /// Puts the ends `property` names back to `auto`.
    pub(crate) fn unset(&mut self, property: &str) {
        let auto = GridLinePlacement::new(GridPlacement::Auto, GridPlacement::Auto);
        self.declare(property, auto);
    }

    pub(crate) fn merge_with(&mut self, later: &Self) {
        self.column.merge_with(later.column);
        self.row.merge_with(later.row);
    }

    /// Writes each axis that has a declared end onto `computed`.
    pub(crate) fn apply(self, computed: &mut ComputedStyle) {
        if let Some(line) = self.column.line() {
            computed.set_grid_column(line);
        }
        if let Some(line) = self.row.line() {
            computed.set_grid_row(line);
        }
    }
}

/// Both ends as `line` gives them.
const fn both(line: GridLinePlacement) -> Ends {
    Ends {
        start: Some(line.start()),
        end: Some(line.end()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: i16, end: i16) -> GridLinePlacement {
        GridLinePlacement::new(GridPlacement::Line(start), GridPlacement::Line(end))
    }

    #[test]
    fn test_a_longhand_replaces_one_end_and_unset_returns_it_to_auto() {
        let mut ends = GridEnds::default();
        ends.declare("grid-column", line(1, 2));
        ends.declare("grid-column-end", line(5, 9));
        ends.declare("grid-row-start", line(3, 4));
        ends.unset("grid-column-start");

        let mut computed = ComputedStyle::default();
        ends.apply(&mut computed);

        let column = computed.grid_column().copied();
        assert_eq!(
            column,
            Some(GridLinePlacement::new(
                GridPlacement::Auto,
                GridPlacement::Line(5)
            ))
        );
        let row = computed.grid_row().copied();
        assert_eq!(
            row,
            Some(GridLinePlacement::new(
                GridPlacement::Line(3),
                GridPlacement::Auto
            ))
        );
    }

    #[test]
    fn test_nothing_declared_leaves_the_style_alone() {
        let mut computed = ComputedStyle::default();
        GridEnds::default().apply(&mut computed);
        assert_eq!(computed, ComputedStyle::default());
    }
}
