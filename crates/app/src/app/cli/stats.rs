//! `module stats`: the counters a running bar reports, as a table or as JSON.

use super::inspect::{Format, table};
use cranky_control::stats::{ModuleEntry, StatsAnswer};
use serde_json::json;

/// The stages that have a column, in the order of the table; the rest are only in `--json`.
const STAGES: [&str; 4] = ["script", "diff", "layout", "paint"];

/// `answer` as `format` says: a table with a line per module, outputs summed, or the JSON
/// object `{"stats": {"modules": [...]}}` whose keys are stable.
pub(in crate::app) fn render(answer: &StatsAnswer, format: Format) -> String {
    match format {
        Format::Json => format!("{}\n", json!({ "stats": answer.to_json() })),
        Format::Text => {
            let head = [
                "MODULE", "STATE", "STAGE", "RENDERS", "SKIPPED", "ERRORS", "SCRIPT", "DIFF",
                "LAYOUT", "PAINT", "TOTAL", "LAST",
            ]
            .map(str::to_owned);
            let rows: Vec<Vec<String>> = std::iter::once(head.to_vec())
                .chain(answer.modules().iter().map(cells))
                .collect();
            table(&rows)
        }
    }
}

/// The table cells of one module.
fn cells(entry: &ModuleEntry) -> Vec<String> {
    let mut cells = vec![
        entry.module().to_owned(),
        entry.state().as_str().to_owned(),
        stage_cell(entry),
        entry.renders().to_string(),
        entry.skipped().to_string(),
        entry.script_error_total().to_string(),
    ];
    cells.extend(STAGES.map(|stage| milliseconds(entry.stage_total_us(stage))));
    cells.push(milliseconds(entry.total_us()));
    cells.push(
        entry
            .last_render_age_ms()
            .map_or_else(|| "-".to_owned(), age),
    );
    cells
}

/// The stage the module is in and for how long (`script 12s`), or `-` when it is in none long
/// enough to be reported.
fn stage_cell(entry: &ModuleEntry) -> String {
    match (entry.stage(), entry.stage_age_ms()) {
        (Some(stage), Some(millis)) => format!("{stage} {}", age(millis)),
        _ => "-".to_owned(),
    }
}

/// `micros` in milliseconds with one decimal, rounded.
fn milliseconds(micros: u64) -> String {
    let tenths = micros.saturating_add(50) / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// `millis` as a whole number of the largest unit it fills: `ms`, `s`, `m` or `h`.
fn age(millis: u64) -> String {
    match millis {
        0..1000 => format!("{millis}ms"),
        1000..60_000 => format!("{}s", millis / 1000),
        60_000..3_600_000 => format!("{}m", millis / 60_000),
        _ => format!("{}h", millis / 3_600_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_control::stats::{ModuleState, MonitorRow, MonitorState, StageStats};
    use serde_json::Value;

    fn stage(total_us: u64) -> StageStats {
        StageStats::new(1, total_us, total_us)
    }

    fn sample() -> StatsAnswer {
        let dp1 = MonitorRow::new(10, 4)
            .with_ages(Some(800), Some(5000))
            .with_stage("script", stage(1_240))
            .with_stage("layout", stage(10_000))
            .with_stage("layout.tree", stage(7_000))
            .with_stage("paint", stage(2_960));
        let hdmi = MonitorRow::new(2, 0)
            .with_state(MonitorState::Disconnected)
            .with_ages(Some(90_000), None)
            .with_stage("script", stage(60));
        let clock = ModuleEntry::new("main/clock", ModuleState::Running)
            .with_since_ms(1000)
            .with_refresh("time", 12)
            .with_script_error("render", 2)
            .with_script_error("callback", 1)
            .with_monitor("DP-1", dp1)
            .with_monitor("HDMI-A-1", hdmi);
        let stuck =
            ModuleEntry::new("main/stuck", ModuleState::InStage).with_stage("script", 12_000);
        let old = ModuleEntry::new("main/old", ModuleState::Dead);
        StatsAnswer::new(vec![clock, stuck, old])
    }

    #[test]
    fn test_the_text_table_has_a_line_per_module_with_the_outputs_summed() {
        let expected = [
            "MODULE      STATE     STAGE       RENDERS  SKIPPED  ERRORS  SCRIPT  DIFF  LAYOUT  PAINT  TOTAL  LAST",
            "main/clock  running   -           12       4        3       1.3     0.0   10.0    3.0    14.3   800ms",
            "main/stuck  in_stage  script 12s  0        0        0       0.0     0.0   0.0     0.0    0.0    -",
            "main/old    dead      -           0        0        0       0.0     0.0   0.0     0.0    0.0    -",
            "",
        ];

        assert_eq!(render(&sample(), Format::Text), expected.join("\n"));
    }

    #[test]
    fn test_no_modules_is_a_header_only_table_and_an_empty_list() {
        assert_eq!(
            render(&StatsAnswer::default(), Format::Text),
            "MODULE  STATE  STAGE  RENDERS  SKIPPED  ERRORS  SCRIPT  DIFF  LAYOUT  PAINT  TOTAL  LAST\n"
        );
        assert_eq!(
            render(&StatsAnswer::default(), Format::Json),
            "{\"stats\":{\"modules\":[]}}\n"
        );
    }

    #[test]
    fn test_a_module_in_a_stage_has_its_stage_and_age_in_the_json() {
        let value: Value = serde_json::from_str(&render(&sample(), Format::Json)).unwrap();
        let stuck = &value["stats"]["modules"][1];
        assert_eq!(stuck["state"], "in_stage");
        assert_eq!(
            (&stuck["stage"], &stuck["stage_age_ms"]),
            (&json!("script"), &json!(12_000))
        );
    }

    #[test]
    fn test_the_json_is_the_answer_under_stats_on_one_line() {
        let text = render(&sample(), Format::Json);
        assert_eq!(text.matches('\n').count(), 1);
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value, json!({ "stats": sample().to_json() }));
        let clock = &value["stats"]["modules"][0];
        assert_eq!(
            clock["monitors"]["DP-1"]["stages"]["layout.tree"]["max_us"],
            7000
        );
        assert_eq!(clock["monitors"]["HDMI-A-1"]["state"], "disconnected");
        assert_eq!(value["stats"]["modules"][2]["state"], "dead");
        assert_eq!(clock["script_errors"], json!({"callback": 1, "render": 2}));
        assert_eq!(value["stats"]["modules"][1]["script_errors"], json!({}));
    }

    #[test]
    fn test_a_time_is_rounded_to_a_tenth_of_a_millisecond() {
        assert_eq!(milliseconds(0), "0.0");
        assert_eq!(milliseconds(49), "0.0");
        assert_eq!(milliseconds(50), "0.1");
        assert_eq!(milliseconds(1_250), "1.3");
        assert_eq!(milliseconds(51_200), "51.2");
        assert_eq!(milliseconds(u64::MAX), "18446744073709551.6");
    }

    #[test]
    fn test_an_age_takes_the_largest_unit_it_fills() {
        let ages = [
            0, 999, 1000, 59_999, 60_000, 3_599_999, 3_600_000, 90_000_000,
        ];
        let shown: Vec<String> = ages.into_iter().map(age).collect();
        assert_eq!(
            shown,
            ["0ms", "999ms", "1s", "59s", "1m", "59m", "1h", "25h"]
        );
    }
}
