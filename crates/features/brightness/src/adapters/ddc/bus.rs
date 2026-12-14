//! Which i2c bus carries the DDC/CI of each external output.
use std::path::Path;

use crate::adapters::sysfs::output_of_entry;
use crate::domain::is_internal;

/// The external outputs listed in `drm_dir` with the i2c bus of their `ddc` link, sorted by
/// output; an output with no such link, and every laptop panel, is left out.
pub(super) fn external_buses(drm_dir: &Path) -> Vec<(String, u32)> {
    let Ok(entries) = std::fs::read_dir(drm_dir) else {
        return Vec::new();
    };
    let mut buses: Vec<(String, u32)> = entries
        .flatten()
        .filter_map(|entry| {
            let output = output_of_entry(entry.file_name().to_str()?)?;
            let bus = bus_of(&entry.path().join("ddc"))?;
            (!is_internal(&output)).then_some((output, bus))
        })
        .collect();
    buses.sort();
    buses.dedup_by(|later, earlier| later.0 == earlier.0);
    buses
}

/// The bus number a `ddc` link points to, as in `../../../i2c-5` → 5.
fn bus_of(link: &Path) -> Option<u32> {
    let target = std::fs::read_link(link).ok()?;
    let name = target.file_name()?.to_str()?;
    name.strip_prefix("i2c-")?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn add(home: &cranky_test_utils::TestHome, entry: &str, link: Option<&str>) {
        let directory = home.path().join(entry);
        std::fs::create_dir_all(&directory).unwrap();
        let Some(target) = link else {
            return;
        };
        symlink(target, directory.join("ddc")).unwrap();
    }

    fn tree(entries: &[(&str, Option<&str>)]) -> cranky_test_utils::TestHome {
        let home = cranky_test_utils::TestHome::new("ddc-bus");
        for (entry, link) in entries {
            add(&home, entry, *link);
        }
        home
    }

    #[test]
    fn test_an_external_output_maps_to_the_bus_its_ddc_link_names() {
        let home = tree(&[
            ("card1-DP-1", Some("../../../i2c-5")),
            ("card1-HDMI-A-1", Some("../../../i2c-4")),
        ]);
        let found = external_buses(home.path());
        assert_eq!(
            found,
            [("DP-1".to_string(), 5), ("HDMI-A-1".to_string(), 4)]
        );
    }

    #[test]
    fn test_internal_panels_outputs_without_a_link_and_other_entries_are_left_out() {
        let home = tree(&[
            ("card1-eDP-1", Some("../../../i2c-3")),
            ("card1-DP-2", None),
            ("card1-DP-3", Some("../../../not-a-bus")),
            ("version", None),
            ("card1", None),
        ]);
        assert_eq!(external_buses(home.path()), Vec::<(String, u32)>::new());
    }

    #[test]
    fn test_a_missing_directory_lists_nothing() {
        assert_eq!(
            external_buses(Path::new("/nonexistent/drm")),
            Vec::<(String, u32)>::new()
        );
    }
}
