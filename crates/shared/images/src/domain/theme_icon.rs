//! Which icon of a theme is asked for, and how large.

use super::limits::SIDE_CEILING;
use cranky_primitives::numeric::f32_to_u32;
use std::path::{Path, PathBuf};

/// The size an icon is wanted at: the theme size it is looked up by, and the pixels its longer
/// side gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IconSize {
    logical: u16,
    pixels: u32,
}

impl IconSize {
    /// An icon of `logical` pixels drawn at `scale`: a scale below 1 counts as 1, the result is
    /// rounded up and kept between one pixel and 2048; the loader also keeps it within the
    /// `[images]` side limit.
    #[must_use]
    pub fn new(logical: u16, scale: f32) -> Self {
        let pixels = f32_to_u32((f32::from(logical) * scale.max(1.0)).ceil());
        Self {
            logical,
            pixels: pixels.clamp(1, SIDE_CEILING),
        }
    }

    /// The size icon themes are searched for.
    #[must_use]
    pub const fn logical(self) -> u16 {
        self.logical
    }

    /// The length of the longer side of the loaded picture.
    #[must_use]
    pub const fn pixels(self) -> u32 {
        self.pixels
    }
}

/// One icon to load: its name, the directory searched before the themes, and its size.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconRequest {
    name: String,
    theme_dir: Option<PathBuf>,
    size: IconSize,
}

impl IconRequest {
    /// The icon called `name` (a theme name or an absolute path to a file), looked for in
    /// `theme_dir` first.
    #[must_use]
    pub fn new(name: impl Into<String>, theme_dir: Option<PathBuf>, size: IconSize) -> Self {
        Self {
            name: name.into(),
            theme_dir,
            size,
        }
    }

    /// The name as given.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The directory searched before the themes.
    #[must_use]
    pub fn theme_dir(&self) -> Option<&Path> {
        self.theme_dir.as_deref()
    }

    /// The size wanted.
    #[must_use]
    pub const fn size(&self) -> IconSize {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_scales_rounds_up_and_stays_within_the_limits() {
        assert_eq!(IconSize::new(24, 3.0).pixels(), 72);
        assert_eq!(IconSize::new(16, 0.5).pixels(), 16);
        assert_eq!(IconSize::new(16, 1.01).pixels(), 17);
        assert_eq!(IconSize::new(0, 1.0).pixels(), 1);
        assert_eq!(IconSize::new(1000, 3.0).pixels(), SIDE_CEILING);
        assert_eq!(IconSize::new(24, 3.0).logical(), 24);
    }
}
