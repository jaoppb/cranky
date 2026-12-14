//! Which output each backlight lights.
use std::collections::BTreeMap;

use super::Backlight;

/// The output name prefixes of a laptop's own panel.
const INTERNAL_PREFIXES: [&str; 3] = ["eDP", "LVDS", "DSI"];

/// Each backlight under the output it lights.
///
/// That is the output its device path goes through, or else the first internal panel among
/// `outputs` that no other backlight lights. A backlight with no output is left out, and when two
/// light the same output the first by name keeps it.
#[must_use]
pub fn assign(mut backlights: Vec<Backlight>, outputs: &[String]) -> BTreeMap<String, Backlight> {
    backlights.sort_by(|left, right| left.name().cmp(right.name()));
    let mut assigned = BTreeMap::new();
    for backlight in backlights
        .iter()
        .filter(|backlight| backlight.connector().is_some())
    {
        if let Some(connector) = backlight.connector() {
            assigned
                .entry(connector.to_string())
                .or_insert_with(|| backlight.clone());
        }
    }
    for backlight in backlights
        .iter()
        .filter(|backlight| backlight.connector().is_none())
    {
        let free = outputs
            .iter()
            .find(|output| is_internal(output) && !assigned.contains_key(*output));
        if let Some(output) = free {
            assigned.insert(output.clone(), backlight.clone());
        }
    }
    assigned
}

/// Whether `output` names a laptop panel.
#[must_use]
pub fn is_internal(output: &str) -> bool {
    INTERNAL_PREFIXES
        .iter()
        .any(|prefix| output.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(name: &str, connector: Option<&str>) -> Backlight {
        Backlight::new(name, 1, 10).on_connector(connector.map(str::to_string))
    }

    fn outputs(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    fn names(assigned: &BTreeMap<String, Backlight>) -> Vec<(&str, &str)> {
        assigned
            .iter()
            .map(|(output, backlight)| (output.as_str(), backlight.name()))
            .collect()
    }

    #[test]
    fn test_a_backlight_goes_to_the_output_of_its_path() {
        let assigned = assign(vec![lit("bl", Some("DP-2"))], &outputs(&["eDP-1", "DP-2"]));
        assert_eq!(names(&assigned), [("DP-2", "bl")]);
    }

    #[test]
    fn test_a_backlight_without_an_output_goes_to_the_first_internal_panel() {
        let all = outputs(&["DP-1", "LVDS-1", "eDP-1"]);
        let assigned = assign(vec![lit("acpi_video0", None)], &all);
        assert_eq!(names(&assigned), [("LVDS-1", "acpi_video0")]);
    }

    #[test]
    fn test_a_panel_already_lit_by_its_own_path_is_not_taken_by_a_stray_backlight() {
        let all = outputs(&["eDP-1"]);
        let both = vec![lit("acpi_video0", None), lit("intel", Some("eDP-1"))];
        assert_eq!(names(&assign(both, &all)), [("eDP-1", "intel")]);
    }

    #[test]
    fn test_with_no_internal_panel_a_stray_backlight_is_left_out() {
        let assigned = assign(
            vec![lit("acpi_video0", None)],
            &outputs(&["DP-1", "HDMI-A-1"]),
        );
        assert!(assigned.is_empty());
    }

    #[test]
    fn test_two_backlights_on_one_output_keep_the_first_by_name() {
        let both = vec![lit("b_bl", Some("eDP-1")), lit("a_bl", Some("eDP-1"))];
        assert_eq!(names(&assign(both, &[])), [("eDP-1", "a_bl")]);
    }
}
