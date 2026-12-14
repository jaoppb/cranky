//! One backlight device and the arithmetic between its raw level and a percentage.
use std::path::{Component, Path};

/// A backlight of `/sys/class/backlight`: its level now and its highest level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backlight {
    name: String,
    connector: Option<String>,
    level: u64,
    max_level: u64,
}

impl Backlight {
    /// The backlight `name`, at `level` of at most `max_level`, with no known output yet.
    #[must_use]
    pub fn new(name: impl Into<String>, level: u64, max_level: u64) -> Self {
        Self {
            name: name.into(),
            connector: None,
            level,
            max_level,
        }
    }

    /// This backlight, known to light the output `connector`.
    #[must_use]
    pub fn on_connector(mut self, connector: Option<String>) -> Self {
        self.connector = connector;
        self
    }

    /// The device name, as in `/sys/class/backlight/<name>`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The output the device path leads through, when it does.
    #[must_use]
    pub fn connector(&self) -> Option<&str> {
        self.connector.as_deref()
    }

    /// The level now as a percentage of the highest, from 0 to 100.
    #[must_use]
    pub fn percent(&self) -> u8 {
        if self.max_level == 0 {
            return 0;
        }
        let max_level = u128::from(self.max_level);
        let scaled = u128::from(self.level).min(max_level).saturating_mul(100);
        let nearest = scaled.saturating_add(max_level.saturating_div(2));
        u8::try_from(nearest.checked_div(max_level).unwrap_or(0)).unwrap_or(100)
    }

    /// The level that stands for `percent` of the highest, never zero so the screen stays lit.
    #[must_use]
    pub fn level_for(&self, percent: u8) -> u64 {
        let scaled = self.max_level.saturating_mul(u64::from(percent.min(100)));
        (scaled.saturating_add(50).saturating_div(100)).clamp(1, self.max_level.max(1))
    }
}

/// The output a backlight's resolved device path goes through, as in
/// `.../drm/card1/card1-eDP-1/amdgpu_bl1` → `eDP-1`.
#[must_use]
pub fn connector_of(device_path: &Path) -> Option<String> {
    device_path.components().find_map(|component| {
        let Component::Normal(part) = component else {
            return None;
        };
        let text = part.to_str()?;
        let rest = text.strip_prefix("card")?;
        let (digits, connector) = rest.split_once('-')?;
        let numbered = !digits.is_empty() && digits.chars().all(|digit| digit.is_ascii_digit());
        (numbered && !connector.is_empty()).then(|| connector.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_percent_rounds_to_the_nearest_whole_percentage() {
        assert_eq!(Backlight::new("bl", 0, 255).percent(), 0);
        assert_eq!(Backlight::new("bl", 255, 255).percent(), 100);
        assert_eq!(Backlight::new("bl", 128, 255).percent(), 50);
        assert_eq!(Backlight::new("bl", 3, 1000).percent(), 0);
        assert_eq!(Backlight::new("bl", 5, 1000).percent(), 1);
    }

    #[test]
    fn test_percent_of_a_broken_device_does_not_panic_or_overflow() {
        assert_eq!(Backlight::new("bl", 5, 0).percent(), 0);
        assert_eq!(Backlight::new("bl", 900, 100).percent(), 100);
        assert_eq!(Backlight::new("bl", u64::MAX, u64::MAX).percent(), 100);
    }

    #[test]
    fn test_level_for_scales_to_the_maximum_and_never_goes_dark() {
        let backlight = Backlight::new("bl", 0, 255);
        assert_eq!(backlight.level_for(100), 255);
        assert_eq!(backlight.level_for(50), 128);
        assert_eq!(backlight.level_for(1), 3);
        assert_eq!(Backlight::new("bl", 0, 10).level_for(1), 1);
        assert_eq!(Backlight::new("bl", 0, 0).level_for(50), 1);
        assert_eq!(backlight.level_for(200), 255);
    }

    #[test]
    fn test_level_for_and_percent_round_trip() {
        let backlight = Backlight::new("bl", 0, 96000);
        for percent in 1..=100_u8 {
            let level = backlight.level_for(percent);
            assert_eq!(Backlight::new("bl", level, 96000).percent(), percent);
        }
    }

    #[test]
    fn test_connector_is_the_output_in_the_drm_part_of_the_path() {
        let path = Path::new(
            "/sys/devices/pci0000:00/0000:00:08.1/0000:04:00.0/drm/card1/card1-eDP-1/amdgpu_bl1",
        );
        assert_eq!(connector_of(path).as_deref(), Some("eDP-1"));
        let display_port = Path::new("/sys/devices/x/drm/card0/card0-DP-3/dp_aux_backlight");
        assert_eq!(connector_of(display_port).as_deref(), Some("DP-3"));
    }

    #[test]
    fn test_a_path_through_no_connector_has_none() {
        let acpi = Path::new("/sys/devices/pci0000:00/LNXSYSTM:00/LNXSYBUS:00/acpi_video0");
        assert_eq!(connector_of(acpi), None);
        assert_eq!(connector_of(Path::new("/sys/devices/card1/foo")), None);
        assert_eq!(connector_of(Path::new("/x/cardx-eDP-1/y")), None);
        assert_eq!(connector_of(Path::new("/x/card1-/y")), None);
    }

    #[test]
    fn test_a_backlight_keeps_its_connector() {
        let backlight = Backlight::new("bl", 1, 2).on_connector(Some("eDP-1".into()));
        assert_eq!(backlight.connector(), Some("eDP-1"));
        assert_eq!(backlight.name(), "bl");
    }
}
