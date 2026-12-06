//! Tray icon data and tooltip: theme names, decoded images, the cache key for name lookups, and the
//! tooltip an item asks to show (an optional icon, a title and a description).
use cranky_primitives::BinaryData;
use cranky_primitives::geometry::Size;
use serde::{Deserialize, Serialize};

/// The name of an icon in an icon theme.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct IconName(String);

impl IconName {
    /// Wraps an icon name as reported.
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }
    /// The icon name as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A directory an item asks icons to be looked up in first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct IconThemePath(String);

impl IconThemePath {
    /// Wraps a theme path as reported.
    pub fn new(path: impl Into<String>) -> Self {
        Self(path.into())
    }
}

/// What identifies an icon in the cache: its name and the theme path it was looked up in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconCacheKey {
    name: IconName,
    theme_path: Option<IconThemePath>,
}

impl IconCacheKey {
    /// The key of the icon called `name` in `theme_path`.
    #[must_use]
    pub const fn new(name: IconName, theme_path: Option<IconThemePath>) -> Self {
        Self { name, theme_path }
    }
}

/// Pixels an item supplied for its icon.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IconImage {
    data: BinaryData,
    size: Size,
}

impl IconImage {
    /// Pairs the pixel data with its size.
    pub fn new(data: impl Into<BinaryData>, size: Size) -> Self {
        Self {
            data: data.into(),
            size,
        }
    }
    /// The pixel data.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    /// The size of the image in pixels.
    #[must_use]
    pub const fn size(&self) -> &Size {
        &self.size
    }
}

/// The icon of a tray item: a theme name, pixels, or both.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum SystrayIcon {
    /// An icon given both by theme name and by pixels.
    Both {
        /// The name to look up in an icon theme.
        name: IconName,
        /// The pixels the item supplied.
        image: IconImage,
    },
    /// An icon given by theme name alone.
    NameOnly {
        /// The name to look up in an icon theme.
        name: IconName,
    },
    /// An icon given by pixels alone.
    ImageOnly {
        /// The pixels the item supplied.
        image: IconImage,
    },
}

impl SystrayIcon {
    /// The icon made of `name` and `image`, or `None` when both are missing.
    #[must_use]
    pub fn new(name: Option<IconName>, image: Option<IconImage>) -> Option<Self> {
        match (name, image) {
            (Some(name), Some(image)) => Some(Self::Both { name, image }),
            (Some(name), None) => Some(Self::NameOnly { name }),
            (None, Some(image)) => Some(Self::ImageOnly { image }),
            (None, None) => None,
        }
    }

    /// The theme name, when the icon has one.
    #[must_use]
    pub const fn name(&self) -> Option<&IconName> {
        match self {
            Self::Both { name, .. } | Self::NameOnly { name } => Some(name),
            Self::ImageOnly { .. } => None,
        }
    }

    /// The pixels, when the icon has them.
    #[must_use]
    pub const fn image(&self) -> Option<&IconImage> {
        match self {
            Self::Both { image, .. } | Self::ImageOnly { image } => Some(image),
            Self::NameOnly { .. } => None,
        }
    }
}

/// The title of an item's tooltip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct SystrayTooltipTitle(String);

impl SystrayTooltipTitle {
    /// Wraps a tooltip title as reported.
    pub fn new(title: impl Into<String>) -> Self {
        Self(title.into())
    }
    /// The title as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The description in an item's tooltip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct SystrayTooltipDescription(String);

impl SystrayTooltipDescription {
    /// Wraps a tooltip description as reported.
    pub fn new(desc: impl Into<String>) -> Self {
        Self(desc.into())
    }
    /// The description as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What an item shows when the pointer rests on it: an icon, a title and a description.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SystrayTooltip {
    icon: Option<SystrayIcon>,
    title: SystrayTooltipTitle,
    description: SystrayTooltipDescription,
}

impl SystrayTooltip {
    /// The tooltip made of `icon`, `title` and `description`.
    #[must_use]
    pub const fn new(
        icon: Option<SystrayIcon>,
        title: SystrayTooltipTitle,
        description: SystrayTooltipDescription,
    ) -> Self {
        Self {
            icon,
            title,
            description,
        }
    }

    /// The icon shown in the tooltip, if any.
    #[must_use]
    pub const fn icon(&self) -> Option<&SystrayIcon> {
        self.icon.as_ref()
    }

    /// The tooltip's title.
    #[must_use]
    pub const fn title(&self) -> &SystrayTooltipTitle {
        &self.title
    }

    /// The tooltip's description.
    #[must_use]
    pub const fn description(&self) -> &SystrayTooltipDescription {
        &self.description
    }
}
