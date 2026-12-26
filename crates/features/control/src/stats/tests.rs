use super::*;
use crate::domain::{ErrorCode, MAX_LINE_BYTES, Reply, decode_reply, encode_reply};
use crate::instances::Answer;
use serde_json::{Value, json};

const SIGNALS: [&str; 11] = [
    "time",
    "hyprland",
    "dbus",
    "systray",
    "metrics",
    "mpris",
    "battery",
    "brightness",
    "audio",
    "notifications",
    "bars",
];

const STAGES: [&str; 9] = [
    "script",
    "diff",
    "layout",
    "layout.styles",
    "layout.tree",
    "layout.floating",
    "paint",
    "paint.bar",
    "paint.floating",
];

fn documented() -> Value {
    json!({"modules": [
        {"module": "top/clock", "state": "running", "since_ms": 86_400_000,
         "refreshes": {"time": 420},
         "script_errors": {"refresh": 1, "render": 3},
         "monitors": {
           "DP-1": {"renders": 420, "skipped": 380,
                    "last_render_age_ms": 812, "last_change_age_ms": 60_812,
                    "stages": {"script": {"count": 420, "total_us": 51_200, "max_us": 900},
                               "layout": {"count": 40, "total_us": 9000, "max_us": 700},
                               "layout.tree": {"count": 40, "total_us": 5000, "max_us": 400}}},
           "HDMI-A-1": {"state": "disconnected", "renders": 12, "skipped": 0,
                        "last_render_age_ms": 7_200_000, "last_change_age_ms": 7_200_000,
                        "stages": {"script": {"count": 12, "total_us": 900, "max_us": 120}}}}}
    ]})
}

fn documented_answer() -> StatsAnswer {
    let dp1 = MonitorRow::new(420, 380)
        .with_ages(Some(812), Some(60_812))
        .with_stage("script", StageStats::new(420, 51_200, 900))
        .with_stage("layout", StageStats::new(40, 9000, 700))
        .with_stage("layout.tree", StageStats::new(40, 5000, 400));
    let hdmi = MonitorRow::new(12, 0)
        .with_state(MonitorState::Disconnected)
        .with_ages(Some(7_200_000), Some(7_200_000))
        .with_stage("script", StageStats::new(12, 900, 120));
    StatsAnswer::new(vec![
        ModuleEntry::new("top/clock", ModuleState::Running)
            .with_since_ms(86_400_000)
            .with_refresh("time", 420)
            .with_script_error("refresh", 1)
            .with_script_error("render", 3)
            .with_monitor("DP-1", dp1)
            .with_monitor("HDMI-A-1", hdmi),
    ])
}

#[test]
fn test_the_documented_example_round_trips_and_encodes_to_its_json() {
    let answer = documented_answer();
    assert_eq!(answer.to_json(), documented());
    assert_eq!(StatsAnswer::from_json(&documented()), Some(answer));
}

#[test]
fn test_the_script_errors_are_read_by_kind_and_summed() {
    let answer = documented_answer();
    let entry = answer.modules().first().unwrap();
    assert_eq!(entry.script_errors().get("render"), Some(&3));
    assert_eq!(entry.script_error_total(), 4);
    let bare = ModuleEntry::new("main/bare", ModuleState::Running);
    assert_eq!(bare.script_error_total(), 0);
}

#[test]
fn test_a_script_error_count_of_the_wrong_type_does_not_read() {
    let fixture = json!({"modules": [{"module": "a/b", "script_errors": {"render": "many"}}]});
    assert_eq!(StatsAnswer::from_json(&fixture), None);
}

#[test]
fn test_the_decoder_ignores_an_unknown_key_at_every_level() {
    let fixture = json!({"extra": 1, "modules": [
        {"module": "main/clock", "state": "running", "since_ms": 5, "extra": [],
         "refreshes": {"time": 2},
         "monitors": {"DP-1": {"renders": 3, "skipped": 1, "extra": "x",
            "stages": {"script": {"count": 1, "total_us": 10, "max_us": 10, "extra": 0}}}}}]});
    let answer = StatsAnswer::from_json(&fixture).unwrap();
    let entry = answer.modules().first().unwrap();
    let row = entry.monitors().get("DP-1").unwrap();
    assert_eq!((entry.since_ms(), row.renders(), row.skipped()), (5, 3, 1));
    assert_eq!(
        row.stages().get("script"),
        Some(&StageStats::new(1, 10, 10))
    );
    assert_eq!(entry.refreshes().get("time"), Some(&2));
}

#[test]
fn test_a_missing_counter_reads_as_zero_and_a_missing_map_as_empty() {
    let fixture = json!({"modules": [
        {"module": "main/clock", "state": "running",
         "monitors": {"DP-1": {"stages": {"script": {"count": 4}}}}},
        {"module": "main/bare"}]});
    let answer = StatsAnswer::from_json(&fixture).unwrap();
    let clock = answer.modules().first().unwrap();
    let row = clock.monitors().get("DP-1").unwrap();
    assert_eq!((clock.since_ms(), row.renders(), row.skipped()), (0, 0, 0));
    assert_eq!(row.stages().get("script"), Some(&StageStats::new(4, 0, 0)));
    assert_eq!(row.last_render_age_ms(), None);
    assert!(clock.refreshes().is_empty());
    assert!(clock.script_errors().is_empty());
    let bare = answer.modules().get(1).unwrap();
    assert!(bare.monitors().is_empty() && bare.refreshes().is_empty());
}

#[test]
fn test_an_unknown_state_is_kept_as_text_and_written_back() {
    let fixture = json!({"modules": [
        {"module": "main/clock", "state": "hibernating", "since_ms": 1, "refreshes": {}, "script_errors": {},
         "monitors": {"DP-1": {"state": "asleep", "renders": 0, "skipped": 0, "stages": {}}}}]});
    let answer = StatsAnswer::from_json(&fixture).unwrap();
    let entry = answer.modules().first().unwrap();
    assert_eq!(entry.state(), &ModuleState::Other("hibernating".to_owned()));
    let row = entry.monitors().get("DP-1").unwrap();
    assert_eq!(row.state(), &MonitorState::Other("asleep".to_owned()));
    assert!(!entry.state().is_running());
    assert_eq!(answer.to_json(), fixture);
}

#[test]
fn test_a_value_of_the_wrong_type_is_no_answer() {
    for fixture in [
        json!({"modules": 3}),
        json!({"modules": [{"module": 3}]}),
        json!({"modules": [{"state": "running"}]}),
        json!({"modules": [{"module": "a/b", "since_ms": "soon"}]}),
        json!({"modules": [{"module": "a/b", "monitors": {"DP-1": {"renders": -1}}}]}),
        json!({"modules": [{"module": "a/b", "monitors": {"DP-1": {"stages": {"script": 1}}}}]}),
        json!({"modules": [{"module": "a/b", "refreshes": {"time": "many"}}]}),
        json!({"modules": [{"module": "a/b", "monitors": {"DP-1": {"state": 4}}}]}),
        json!({"modules": [{"module": "a/b", "monitors": {"DP-1": {"last_render_age_ms": "x"}}}]}),
    ] {
        assert_eq!(StatsAnswer::from_json(&fixture), None, "{fixture}");
    }
}

#[test]
fn test_the_total_counts_the_parents_only_and_every_output() {
    let row = |script, tree| {
        MonitorRow::new(1, 0)
            .with_stage("script", StageStats::new(1, script, script))
            .with_stage("layout", StageStats::new(1, 10, 10))
            .with_stage("layout.tree", StageStats::new(1, tree, tree))
            .with_stage("paint.bar", StageStats::new(1, 7, 7))
    };
    let entry = ModuleEntry::new("main/x", ModuleState::Running)
        .with_monitor("DP-1", row(100, 4))
        .with_monitor("DP-2", row(200, 5));
    assert_eq!(entry.total_us(), 320);
    assert_eq!(entry.stage_total_us("layout.tree"), 9);
    assert_eq!(entry.renders(), 2);
}

#[test]
fn test_the_total_saturates() {
    let row = MonitorRow::new(0, 0).with_stage("script", StageStats::new(1, u64::MAX, 1));
    let entry = ModuleEntry::new("main/x", ModuleState::Running)
        .with_monitor("a", row.clone())
        .with_monitor("b", row);
    assert_eq!(entry.total_us(), u64::MAX);
}

fn worst_row() -> MonitorRow {
    STAGES.iter().fold(
        MonitorRow::new(u64::MAX, u64::MAX).with_ages(Some(u64::MAX), Some(u64::MAX)),
        |row, stage| row.with_stage(*stage, StageStats::new(u64::MAX, u64::MAX, u64::MAX)),
    )
}

fn worst_entry(name: &str, state: ModuleState) -> ModuleEntry {
    let refreshed = SIGNALS.iter().fold(
        ModuleEntry::new(name, state).with_since_ms(u64::MAX),
        |entry, signal| entry.with_refresh(*signal, u64::MAX),
    );
    refreshed.with_monitor("DP-1", worst_row()).with_monitor(
        "HDMI-A-1",
        worst_row().with_state(MonitorState::Disconnected),
    )
}

fn worst_answer(entries: usize) -> StatsAnswer {
    StatsAnswer::new(
        (0..entries)
            .map(|index| {
                let state = if index.is_multiple_of(2) {
                    ModuleState::Running
                } else {
                    ModuleState::Unloaded
                };
                worst_entry(&format!("main/module-{index:04}"), state)
            })
            .collect(),
    )
}

fn line_len(answer: &StatsAnswer) -> usize {
    encode_reply(&Ok(Answer::Stats(answer.clone()))).len()
}

/// The most worst-case entries one reply holds.
fn fitting_entries() -> usize {
    let too_many = (1..1000).find(|entries| line_len(&worst_answer(*entries)) > MAX_LINE_BYTES);
    too_many.unwrap_or(usize::MAX).saturating_sub(1)
}

#[test]
fn test_the_largest_answer_that_fits_is_sent_whole() {
    let answer = worst_answer(fitting_entries());
    let reply = stats_reply(answer.clone(), None);
    let line = encode_reply(&reply);
    assert!(line.len() <= MAX_LINE_BYTES, "{}", line.len());
    assert_eq!(decode_reply(line.as_bytes()), Some(reply.clone()));
    assert_eq!(reply, Ok(Answer::Stats(answer)));
}

#[test]
fn test_one_more_entry_is_refused_with_the_hint_only_without_a_name() {
    let larger = worst_answer(fitting_entries().saturating_add(1));
    let refused = stats_reply(larger.clone(), None).unwrap_err();
    assert_eq!(refused.code(), ErrorCode::ReplyTooLarge.as_str());
    assert_eq!(
        refused.message(),
        "the stats of every module do not fit in one reply; pass a module name"
    );
    let named = stats_reply(larger, Some("clock")).unwrap_err();
    assert_eq!(named.code(), "reply_too_large");
    assert_eq!(
        named.message(),
        "the stats of \"clock\" do not fit in one reply"
    );
}

fn padded(extra: usize) -> StatsAnswer {
    let name = format!("main/{}", "a".repeat(extra));
    StatsAnswer::new(vec![ModuleEntry::new(name, ModuleState::Running)])
}

#[test]
fn test_the_limit_counts_the_newline() {
    let extra = MAX_LINE_BYTES.saturating_sub(line_len(&padded(0)));
    assert_eq!(line_len(&padded(extra)), MAX_LINE_BYTES);
    let reply: Reply = stats_reply(padded(extra), None);
    assert!(reply.is_ok());
    assert!(stats_reply(padded(extra.saturating_add(1)), None).is_err());
}

#[test]
fn test_a_module_in_a_stage_writes_its_stage_and_age_and_reads_them_back() {
    let entry = ModuleEntry::new("main/clock", ModuleState::InStage).with_stage("script", 12_000);
    let json = entry.to_json();
    assert_eq!(json["state"], "in_stage");
    assert_eq!(
        (&json["stage"], &json["stage_age_ms"]),
        (&json!("script"), &json!(12_000))
    );

    let back = ModuleEntry::from_json(&json).unwrap();
    assert_eq!(back, entry);
    assert!(back.state().is_running());
}

#[test]
fn test_a_module_in_no_stage_has_neither_key() {
    let json = ModuleEntry::new("main/clock", ModuleState::Running).to_json();
    assert!(json.get("stage").is_none() && json.get("stage_age_ms").is_none());
}
