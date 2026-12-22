use serde::Deserialize;

use crate::domain::{self, BorderRadius, BorderSize, FontFamily, FontSize, PaddingOffset};
use cranky_primitives::color::DrawingColor;

use super::root::default_timebased_duration_ms;

#[derive(Debug, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub(super) enum RenderingModeDto {
    Immediate {
        #[serde(default)]
        fps_limit: Option<u32>,
    },
    Timebased {
        #[serde(default = "default_timebased_duration_ms")]
        duration_ms: u64,
    },
}

impl Default for RenderingModeDto {
    fn default() -> Self {
        Self::Timebased {
            duration_ms: default_timebased_duration_ms(),
        }
    }
}

impl RenderingModeDto {
    #[must_use]
    pub(crate) const fn into_domain(self) -> domain::RenderingMode {
        match self {
            Self::Immediate { fps_limit } => domain::RenderingMode::new_immediate(fps_limit),
            Self::Timebased { duration_ms } => domain::RenderingMode::new_timebased(duration_ms),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct TooltipConfigDto {
    background: Option<String>,
    border_color: Option<String>,
    text_color: Option<String>,
    font: Option<String>,
    size: Option<f32>,
    radius: Option<f32>,
    border_width: Option<f32>,
    padding: Option<u32>,
}

impl TooltipConfigDto {
    #[must_use]
    pub(crate) fn into_domain(self) -> domain::TooltipConfig {
        let config = self.apply_colors(domain::TooltipConfig::default());
        self.apply_font_and_box(config)
    }

    /// Sets each color that is given and parses; a color that does not parse keeps the default.
    fn apply_colors(&self, mut config: domain::TooltipConfig) -> domain::TooltipConfig {
        if let Some(background) = parse_color(self.background.as_deref()) {
            config = config.with_background(background);
        }
        if let Some(border_color) = parse_color(self.border_color.as_deref()) {
            config = config.with_border_color(border_color);
        }
        if let Some(text_color) = parse_color(self.text_color.as_deref()) {
            config = config.with_text_color(text_color);
        }
        config
    }

    /// Sets the font, its size and the box metrics (radius, border width, padding) that are given.
    fn apply_font_and_box(self, mut config: domain::TooltipConfig) -> domain::TooltipConfig {
        if let Some(font) = self.font {
            config = config.with_font(Some(FontFamily::new(font)));
        }
        if let Some(size) = self.size {
            config = config.with_size(Some(FontSize::new(size)));
        }
        if let Some(radius) = self.radius {
            config = config.with_radius(BorderRadius::new(radius));
        }
        if let Some(border_width) = self.border_width {
            config = config.with_border_width(BorderSize::new(border_width));
        }
        if let Some(padding) = self.padding {
            config = config.with_padding(PaddingOffset::new(padding));
        }
        config
    }
}

/// The color `text` names, or `None` when it is absent or does not parse.
fn parse_color(text: Option<&str>) -> Option<DrawingColor> {
    text.and_then(|color| DrawingColor::parse(color).ok())
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct PopupConfigDto {
    #[serde(default)]
    behavior: PopupBehaviorDto,
    #[serde(default)]
    offset: Option<cranky_primitives::PopupOffset>,
    paint: Option<PaintDto>,
    /// Deprecated name of `paint`, removed in v0.21.0.
    embed: Option<PaintDto>,
}

/// Both `paint` and its deprecated name `embed` are set in one popup table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PaintConflict;

/// The `paint` a popup table sets, under either name, or the conflict of setting both.
fn paint_of(
    paint: Option<PaintDto>,
    embed: Option<PaintDto>,
) -> Result<Option<domain::Paint>, PaintConflict> {
    match (paint, embed) {
        (Some(_), Some(_)) => Err(PaintConflict),
        (one, other) => Ok(one.or(other).map(PaintDto::into_domain)),
    }
}

/// The `[bar.<name>.popup]` table: closed to `offset`, `paint` and the deprecated `embed`, so a
/// typo is caught.
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct PopupOverrideDto {
    offset: Option<cranky_primitives::PopupOffset>,
    paint: Option<PaintDto>,
    /// Deprecated name of `paint`, removed in v0.21.0.
    embed: Option<PaintDto>,
}

impl PopupOverrideDto {
    /// The override this table describes.
    ///
    /// # Errors
    ///
    /// Returns [`PaintConflict`] when the table sets both `paint` and `embed`.
    pub(super) fn into_domain(self) -> Result<domain::PopupOverride, PaintConflict> {
        let paint = paint_of(self.paint, self.embed)?;
        Ok(domain::PopupOverride::new(self.offset, paint))
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(super) enum PaintDto {
    #[default]
    Composite,
    Subsurface,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum PopupBehaviorDto {
    PerMonitor,
    PerModule,
    PerModuleAndMonitor,
    #[default]
    Global,
}

impl PopupConfigDto {
    /// The `[popup]` table as the domain config.
    ///
    /// # Errors
    ///
    /// Returns [`PaintConflict`] when the table sets both `paint` and `embed`.
    pub(crate) fn into_domain(self) -> Result<domain::PopupConfig, PaintConflict> {
        let offset = self
            .offset
            .unwrap_or_else(|| cranky_primitives::PopupOffset::new(0, 8));
        let paint = paint_of(self.paint, self.embed)?.unwrap_or_default();
        Ok(domain::PopupConfig::new(
            self.behavior.into_domain(),
            offset,
            paint,
        ))
    }
}

impl PaintDto {
    #[must_use]
    pub(crate) const fn into_domain(self) -> domain::Paint {
        match self {
            Self::Composite => domain::Paint::Composite,
            Self::Subsurface => domain::Paint::Subsurface,
        }
    }
}

impl PopupBehaviorDto {
    #[must_use]
    pub(crate) const fn into_domain(self) -> domain::PopupBehavior {
        match self {
            Self::PerMonitor => domain::PopupBehavior::PerMonitor,
            Self::PerModule => domain::PopupBehavior::PerModule,
            Self::PerModuleAndMonitor => domain::PopupBehavior::PerModuleAndMonitor,
            Self::Global => domain::PopupBehavior::Global,
        }
    }
}
