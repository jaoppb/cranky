//! Reads and writes the backlights through `/sys/class/backlight`.
use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::domain::{Backlight, connector_of};
use crate::ports::{BacklightSource, BacklightWriter, BrightnessError};

/// The directory the kernel lists backlights in.
const BACKLIGHT_DIR: &str = "/sys/class/backlight";
/// The directory the kernel lists the outputs of the graphics cards in.
const DRM_DIR: &str = "/sys/class/drm";

/// The backlights of a sysfs tree: read from it, and written to it directly when the login
/// manager cannot do it.
#[derive(Debug, Clone)]
pub struct SysfsBacklights {
    backlight_dir: PathBuf,
    drm_dir: PathBuf,
}

impl SysfsBacklights {
    /// The backlights of `backlight_dir` and the outputs of `drm_dir`.
    #[must_use]
    pub fn new(backlight_dir: impl Into<PathBuf>, drm_dir: impl Into<PathBuf>) -> Self {
        Self {
            backlight_dir: backlight_dir.into(),
            drm_dir: drm_dir.into(),
        }
    }

    /// The backlights of this machine.
    #[must_use]
    pub fn system() -> Self {
        Self::new(BACKLIGHT_DIR, DRM_DIR)
    }

    /// The `brightness` files of the backlights listed now.
    #[must_use]
    pub fn level_files(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(&self.backlight_dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|entry| entry.path().join("brightness"))
            .collect()
    }

    /// The backlight in `directory`, when its files can be read.
    fn read_one(directory: &Path) -> Option<Backlight> {
        let name = directory.file_name()?.to_str()?;
        let level = read_number(&directory.join("brightness"))?;
        let max_level = read_number(&directory.join("max_brightness"))?;
        let connector = std::fs::canonicalize(directory)
            .ok()
            .and_then(|resolved| connector_of(&resolved));
        Some(Backlight::new(name, level, max_level).on_connector(connector))
    }
}

/// The whole number the file `path` holds.
fn read_number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// The output name in a `card<N>-<output>` entry of the drm directory.
pub(super) fn output_of_entry(entry: &str) -> Option<String> {
    let rest = entry.strip_prefix("card")?;
    let (digits, output) = rest.split_once('-')?;
    let numbered = !digits.is_empty() && digits.chars().all(|digit| digit.is_ascii_digit());
    (numbered && !output.is_empty()).then(|| output.to_string())
}

#[async_trait]
impl BacklightSource for SysfsBacklights {
    async fn backlights(&self) -> Vec<Backlight> {
        let Ok(entries) = std::fs::read_dir(&self.backlight_dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| Self::read_one(&entry.path()))
            .collect()
    }

    async fn outputs(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.drm_dir) else {
            return Vec::new();
        };
        let mut outputs: Vec<String> = entries
            .flatten()
            .filter_map(|entry| output_of_entry(entry.file_name().to_str()?))
            .collect();
        outputs.sort();
        outputs
    }
}

#[async_trait]
impl BacklightWriter for SysfsBacklights {
    async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
        let file = self.backlight_dir.join(device).join("brightness");
        std::fs::write(&file, level.to_string())
            .map_err(|error| BrightnessError::Write(format!("{}: {error}", file.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::block_on;

    /// A fake sysfs: `drm/card1/card1-eDP-1/bl` is the device `class/backlight/bl` links to, and
    /// `class/drm` lists the outputs.
    fn fake_tree(root: &Path) -> SysfsBacklights {
        let device = root.join("devices/drm/card1/card1-eDP-1/bl");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("brightness"), "50\n").unwrap();
        std::fs::write(device.join("max_brightness"), "200\n").unwrap();
        let class = root.join("class/backlight");
        std::fs::create_dir_all(&class).unwrap();
        std::os::unix::fs::symlink(&device, class.join("bl")).unwrap();
        let drm = root.join("class/drm");
        for entry in ["card1", "card1-eDP-1", "card1-DP-2", "version"] {
            std::fs::create_dir_all(drm.join(entry)).unwrap();
        }
        SysfsBacklights::new(class, drm)
    }

    #[test]
    fn test_a_backlight_is_read_with_its_level_maximum_and_output() {
        let home = cranky_test_utils::TestHome::new("brightness-sysfs");
        let sysfs = fake_tree(home.path());
        let backlights = block_on(sysfs.backlights());
        let [backlight] = backlights.as_slice() else {
            panic!("one backlight, got {backlights:?}");
        };
        assert_eq!(backlight.name(), "bl");
        assert_eq!(backlight.percent(), 25);
        assert_eq!(backlight.connector(), Some("eDP-1"));
    }

    #[test]
    fn test_outputs_are_the_connectors_of_the_drm_directory_sorted() {
        let home = cranky_test_utils::TestHome::new("brightness-sysfs");
        let sysfs = fake_tree(home.path());
        assert_eq!(block_on(sysfs.outputs()), ["DP-2", "eDP-1"]);
    }

    #[test]
    fn test_a_missing_or_unreadable_tree_has_no_backlights_and_no_outputs() {
        let sysfs = SysfsBacklights::new("/nonexistent/backlight", "/nonexistent/drm");
        assert_eq!(block_on(sysfs.backlights()), []);
        assert_eq!(block_on(sysfs.outputs()), Vec::<String>::new());
        assert_eq!(sysfs.level_files(), Vec::<PathBuf>::new());
    }

    #[test]
    fn test_a_device_without_a_readable_level_is_skipped() {
        let home = cranky_test_utils::TestHome::new("brightness-sysfs");
        let sysfs = fake_tree(home.path());
        let broken = home.path().join("class/backlight/broken");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join("brightness"), "not a number").unwrap();
        assert_eq!(block_on(sysfs.backlights()).len(), 1);
    }

    #[test]
    fn test_a_write_lands_in_the_brightness_file_and_a_failed_one_is_an_error() {
        let home = cranky_test_utils::TestHome::new("brightness-sysfs");
        let sysfs = fake_tree(home.path());
        block_on(sysfs.write("bl", 120)).unwrap();
        assert_eq!(block_on(sysfs.backlights())[0].percent(), 60);
        let error = block_on(sysfs.write("missing", 1)).unwrap_err();
        assert!(matches!(error, BrightnessError::Write(_)), "{error}");
    }

    #[test]
    fn test_level_files_list_the_brightness_file_of_each_device() {
        let home = cranky_test_utils::TestHome::new("brightness-sysfs");
        let files = fake_tree(home.path()).level_files();
        assert_eq!(files, [home.path().join("class/backlight/bl/brightness")]);
    }
}
