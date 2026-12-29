//! The box an element is drawn as: its four sides, what a declared size covers, and which
//! border properties a CSS name stands for.

/// One side of a box, in the order CSS lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// `*-top`.
    Top,
    /// `*-right`.
    Right,
    /// `*-bottom`.
    Bottom,
    /// `*-left`.
    Left,
}

impl Side {
    /// Every side, top first and clockwise.
    pub(crate) const ALL: [Self; 4] = [Self::Top, Self::Right, Self::Bottom, Self::Left];
}

/// One value for each side of a box.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Sides<T> {
    top: T,
    right: T,
    bottom: T,
    left: T,
}

impl<T> Sides<T> {
    pub(crate) const fn get(&self, side: Side) -> &T {
        match side {
            Side::Top => &self.top,
            Side::Right => &self.right,
            Side::Bottom => &self.bottom,
            Side::Left => &self.left,
        }
    }

    pub(crate) const fn get_mut(&mut self, side: Side) -> &mut T {
        match side {
            Side::Top => &mut self.top,
            Side::Right => &mut self.right,
            Side::Bottom => &mut self.bottom,
            Side::Left => &mut self.left,
        }
    }
}

/// What a declared `width` and `height` measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BoxSizing {
    /// The box with its padding and border; the default, unlike in a browser.
    #[default]
    BorderBox,
    /// The content alone: the padding and border are added around it.
    ContentBox,
}

/// How far out a background is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BackgroundClip {
    /// Under the border too; the default.
    #[default]
    BorderBox,
    /// Inside the border only.
    PaddingBox,
}

/// Which of a border's values a property sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BorderPart {
    Width,
    Color,
    /// Both, as a shorthand does.
    Both,
}

/// The sides and values the border property `name` sets, or `None` for any other property.
pub(crate) fn border_property(name: &str) -> Option<(&'static [Side], BorderPart)> {
    let rest = name.strip_prefix("border")?;
    let named: [(&str, &[Side]); 4] = [
        ("-top", &[Side::Top]),
        ("-right", &[Side::Right]),
        ("-bottom", &[Side::Bottom]),
        ("-left", &[Side::Left]),
    ];
    let (sides, part): (&[Side], &str) = named
        .into_iter()
        .find_map(|(prefix, sides)| Some((sides, rest.strip_prefix(prefix)?)))
        .unwrap_or((&Side::ALL, rest));
    match part {
        "" => Some((sides, BorderPart::Both)),
        "-width" => Some((sides, BorderPart::Width)),
        "-color" => Some((sides, BorderPart::Color)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_each_border_property_names_its_sides_and_values() {
        let both = Some((&Side::ALL[..], BorderPart::Both));
        assert_eq!(border_property("border"), both);
        assert_eq!(
            border_property("border-color"),
            Some((&Side::ALL[..], BorderPart::Color))
        );
        assert_eq!(
            border_property("border-bottom"),
            Some((&[Side::Bottom][..], BorderPart::Both))
        );
        assert_eq!(
            border_property("border-left-width"),
            Some((&[Side::Left][..], BorderPart::Width))
        );
        for other in ["border-radius", "border-image", "border-top-style", "width"] {
            assert_eq!(border_property(other), None, "{other}");
        }
    }
}
