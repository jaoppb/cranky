//! What the lines hold: the deltas of the table, nothing before the baseline, nothing idle.
use super::*;

/// Two intervals of known activity, read back from the file.
fn two_intervals(fixture: &mut Fixture) {
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    fixture.pass("clock", ("DP-1", 3));
    fixture.skipped("clock", "DP-1");
    fixture.refresh("clock", SignalKind::Time);
    fixture.refresh("clock", SignalKind::Time);
    fixture.refresh("battery", SignalKind::Battery);
    fixture.tick(fixture.after(60));
    fixture.pass("clock", ("DP-1", 2));
    fixture.pass("clock", ("HDMI-A-1", 5));
    fixture.tick(fixture.after(120));
}

/// The sum over `lines` of the number at `path` of each line, which is a missing key counted 0.
fn sum(lines: &[&Value], path: &[&str]) -> u64 {
    lines
        .iter()
        .map(|line| {
            path.iter()
                .fold(*line, |value, key| &value[*key])
                .as_u64()
                .unwrap_or(0)
        })
        .sum()
}

/// The path of a number of the script stage of `DP-1` in a line.
fn script(key: &'static str) -> [&'static str; 5] {
    ["monitors", "DP-1", "stages", "script", key]
}

#[test]
fn the_lines_of_two_intervals_add_up_to_the_counters() {
    let mut fixture = Fixture::new("recorder-sums");
    two_intervals(&mut fixture);

    let lines = fixture.lines();
    let clock = of_module(&lines, "top/clock");
    assert_eq!(clock.len(), 2);
    let table = fixture.entry("top", "clock").snapshot();
    let dp1 = &table[&MonitorId::new("DP-1")];
    assert_eq!(sum(&clock, &["monitors", "DP-1", "renders"]), dp1.renders());
    assert_eq!(sum(&clock, &["monitors", "DP-1", "skipped"]), dp1.skipped());
    assert_eq!(
        sum(&clock, &script("count")),
        dp1.segment(Segment::Script).count()
    );
    let total = u64::try_from(dp1.segment(Segment::Script).total().as_micros()).unwrap();
    assert_eq!(sum(&clock, &script("total_us")), total);
    assert_eq!(total, 3000 + 3000 + 1000 + 2000);
}

#[test]
fn another_output_and_the_refreshes_are_summed_too() {
    let mut fixture = Fixture::new("recorder-sums-more");
    two_intervals(&mut fixture);

    let lines = fixture.lines();
    let clock = of_module(&lines, "top/clock");
    assert_eq!(sum(&clock, &["monitors", "HDMI-A-1", "renders"]), 1);
    assert_eq!(sum(&clock, &["refreshes", "time"]), 2);
}

#[test]
fn an_idle_interval_writes_no_line_and_no_file() {
    let mut fixture = Fixture::new("recorder-idle");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));

    fixture.tick(fixture.after(60));
    let lines_after_one = fixture.lines().len();
    fixture.tick(fixture.after(120));

    assert_eq!(lines_after_one, 1);
    assert_eq!(fixture.lines().len(), 1, "the idle interval added nothing");

    let mut empty = Fixture::new("recorder-idle-only");
    empty.configure(ENABLED, empty.after(0));
    empty.tick(empty.after(60));
    assert_eq!(empty.names(), Vec::<String>::new());
}

#[test]
fn an_entry_that_only_refreshed_has_no_monitors_key() {
    let mut fixture = Fixture::new("recorder-refresh-only");
    two_intervals(&mut fixture);

    let lines = fixture.lines();
    let battery = of_module(&lines, "top/battery");
    assert_eq!(battery.len(), 1);
    let keys: Vec<&String> = battery[0].as_object().unwrap().keys().collect();
    assert!(!keys.iter().any(|key| *key == "monitors"), "{keys:?}");
    assert_eq!(battery[0]["refreshes"]["battery"], 1);
}

#[test]
fn a_line_is_compact_json_with_its_keys_in_order_and_zeros_left_out() {
    let mut fixture = Fixture::new("recorder-format");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    fixture.skipped("clock", "DP-1");
    fixture.refresh("clock", SignalKind::Time);
    fixture.tick(fixture.after(60));

    let text = std::fs::read_to_string(fixture.day_file(NOON)).unwrap();
    assert_eq!(
        text,
        concat!(
            r#"{"v":1,"start":1797768000,"interval_s":60,"module":"top/clock","#,
            r#""refreshes":{"time":1},"monitors":{"DP-1":{"renders":2,"skipped":1,"#,
            r#""stages":{"layout":{"count":1,"total_us":1000},"#,
            r#""script":{"count":2,"total_us":4000}}}}}"#,
            "\n"
        )
    );
}

#[test]
fn an_output_with_nothing_new_is_left_out_of_the_line() {
    let mut fixture = Fixture::new("recorder-quiet-output");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    fixture.pass("clock", ("HDMI-A-1", 3));
    fixture.tick(fixture.after(60));
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(120));

    let lines = fixture.lines();
    let second = lines.last().unwrap();
    let outputs: Vec<&String> = second["monitors"].as_object().unwrap().keys().collect();
    assert_eq!(outputs, ["DP-1"]);
}

#[test]
fn the_length_is_rounded_to_a_second_never_below_one_and_start_is_the_baseline() {
    let mut fixture = Fixture::new("recorder-length");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after_millis(200));
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after_millis(200 + 59_600));
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after_millis(200 + 59_600 + 60_400));

    let lengths: Vec<u64> = fixture
        .lines()
        .iter()
        .map(|line| line["interval_s"].as_u64().unwrap())
        .collect();
    let starts: Vec<i64> = fixture
        .lines()
        .iter()
        .map(|line| line["start"].as_i64().unwrap())
        .collect();
    assert_eq!(lengths, [1, 60, 60]);
    assert_eq!(starts[0], NOON);
}

#[test]
fn an_entry_first_seen_after_the_baseline_counts_from_zero() {
    let mut fixture = Fixture::new("recorder-new-entry");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("later", ("DP-1", 4));
    fixture.tick(fixture.after(60));

    let lines = fixture.lines();
    assert_eq!(lines[0]["monitors"]["DP-1"]["renders"], 1);
}

#[test]
fn script_errors_are_written_per_kind_as_the_change_of_each_interval() {
    use cranky_module_runtime::domain::stats::ScriptErrorKind;
    let mut fixture = Fixture::new("recorder-script-errors");
    fixture.configure(ENABLED, fixture.after(0));
    let clock = fixture.entry("top", "clock");
    clock.record_script_error(ScriptErrorKind::Render);
    clock.record_script_error(ScriptErrorKind::Render);
    clock.record_script_error(ScriptErrorKind::Callback);
    fixture.tick(fixture.after(60));
    clock.record_script_error(ScriptErrorKind::Render);
    fixture.tick(fixture.after(120));
    fixture.tick(fixture.after(180));

    let lines = fixture.lines();
    let clock = of_module(&lines, "top/clock");
    assert_eq!(
        clock.len(),
        2,
        "an interval with no error and no pass has no line"
    );
    assert_eq!(
        clock[0]["script_errors"],
        serde_json::json!({"callback": 1, "render": 2})
    );
    assert_eq!(clock[1]["script_errors"], serde_json::json!({"render": 1}));
    assert_eq!(clock[0]["v"], 1);
    assert!(clock[0].get("monitors").is_none());
}
