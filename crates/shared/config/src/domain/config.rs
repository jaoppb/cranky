//! The whole parsed configuration, as published on the hub's config channel.
use super::bars::BarsConfig;
use super::images::ImagesConfig;
use super::module::ModulesConfig;
use super::mpris::MprisConfig;
use super::notifications::NotificationsConfig;
use super::resolution::ResolutionConfig;
use super::stats::StatsConfig;
use super::style::{PopupConfig, TooltipConfig};
use super::types::RenderingMode;
use super::wording::Wording;

/// Everything `config.toml` configures, published on the signal hub's config channel and re-sent
/// on every edit that parses.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    bars: BarsConfig,
    modules: ModulesConfig,
    rendering: RenderingMode,
    resolution: ResolutionConfig,
    metrics: crate::domain::MetricsConfig,
    tooltip: TooltipConfig,
    popup: PopupConfig,
    stats: StatsConfig,
    wording: Wording,
    notifications: NotificationsConfig,
    mpris: MprisConfig,
    images: ImagesConfig,
}

impl Config {
    /// This configuration with its named bars replaced.
    #[must_use]
    pub fn with_bars(mut self, bars: BarsConfig) -> Self {
        self.bars = bars;
        self
    }

    /// This configuration with its `[modules]` table replaced.
    #[must_use]
    pub(crate) fn with_modules(mut self, modules: ModulesConfig) -> Self {
        self.modules = modules;
        self
    }

    /// This configuration with its `[rendering]` table replaced.
    #[must_use]
    pub const fn with_rendering(mut self, rendering: RenderingMode) -> Self {
        self.rendering = rendering;
        self
    }

    /// This configuration with its `[resolution]` table replaced.
    #[must_use]
    pub const fn with_resolution(mut self, resolution: ResolutionConfig) -> Self {
        self.resolution = resolution;
        self
    }

    /// This configuration with its `[metrics]` table replaced.
    #[must_use]
    pub fn with_metrics(mut self, metrics: crate::domain::MetricsConfig) -> Self {
        self.metrics = metrics;
        self
    }

    /// This configuration with its `[tooltip]` table replaced.
    #[must_use]
    pub(crate) fn with_tooltip(mut self, tooltip: TooltipConfig) -> Self {
        self.tooltip = tooltip;
        self
    }

    /// This configuration with its `[popup]` table replaced.
    #[must_use]
    pub const fn with_popup(mut self, popup: PopupConfig) -> Self {
        self.popup = popup;
        self
    }

    /// This configuration with its `[stats]` table replaced.
    #[must_use]
    pub const fn with_stats(mut self, stats: StatsConfig) -> Self {
        self.stats = stats;
        self
    }

    /// This configuration with its `[wording]` table replaced.
    #[must_use]
    pub const fn with_wording(mut self, wording: Wording) -> Self {
        self.wording = wording;
        self
    }

    /// This configuration with its `[notifications]` table replaced.
    #[must_use]
    pub const fn with_notifications(mut self, notifications: NotificationsConfig) -> Self {
        self.notifications = notifications;
        self
    }

    /// This configuration with its `[mpris]` table replaced.
    #[must_use]
    pub fn with_mpris(mut self, mpris: MprisConfig) -> Self {
        self.mpris = mpris;
        self
    }

    /// This configuration with its `[images]` table replaced.
    #[must_use]
    pub const fn with_images(mut self, images: ImagesConfig) -> Self {
        self.images = images;
        self
    }

    /// The limits pictures are loaded and kept under, from the `[images]` table.
    #[must_use]
    pub const fn images(&self) -> &ImagesConfig {
        &self.images
    }

    /// Which media player is the active one, from the `[mpris]` table.
    #[must_use]
    pub const fn mpris(&self) -> &MprisConfig {
        &self.mpris
    }

    /// Whether notifications are received and for how long they show, from the
    /// `[notifications]` table.
    #[must_use]
    pub const fn notifications(&self) -> &NotificationsConfig {
        &self.notifications
    }

    /// How built-in texts are worded, from the `[wording]` table.
    #[must_use]
    pub const fn wording(&self) -> Wording {
        self.wording
    }

    /// The bars, from the `[bar.<name>]` tables.
    #[must_use]
    pub const fn bars(&self) -> &BarsConfig {
        &self.bars
    }

    /// Per-module settings, from the `[modules]` table.
    #[must_use]
    pub const fn modules(&self) -> &ModulesConfig {
        &self.modules
    }

    /// How frames are paced, from the `[rendering]` table.
    #[must_use]
    pub const fn rendering(&self) -> &RenderingMode {
        &self.rendering
    }

    /// Which copy of a module script wins, from the `[resolution]` table.
    #[must_use]
    pub const fn resolution(&self) -> &ResolutionConfig {
        &self.resolution
    }

    /// Settings of the system metrics sampler, from the `[metrics]` table.
    #[must_use]
    pub const fn metrics(&self) -> &crate::domain::MetricsConfig {
        &self.metrics
    }

    /// Tooltip settings, from the `[tooltip]` table.
    #[must_use]
    pub const fn tooltip(&self) -> &TooltipConfig {
        &self.tooltip
    }

    /// How popups are grouped, offset and embedded, from the `[popup]` table.
    #[must_use]
    pub const fn popup(&self) -> &PopupConfig {
        &self.popup
    }

    /// Whether and how often module costs are recorded, from the `[stats]` table.
    #[must_use]
    pub const fn stats(&self) -> &StatsConfig {
        &self.stats
    }
}
