//! Tests of the `[metrics]` table: the keys `MetricsConfig` reads and their defaults.
use super::metrics::{DiskMode, MetricsConfig, ProcessSort};

/// Every key of the bundled `config.toml`'s `[metrics]` table is one `MetricsConfig` reads, so
/// the example never sets a key the sampler silently ignores.
#[test]
fn test_the_bundled_config_sets_only_metrics_keys_the_sampler_reads() {
    let source = cranky_embedded::config::source();
    let table: toml::Table = toml::from_str(source).unwrap();
    let metrics = table["metrics"].as_table().unwrap();
    let known = serde_json::to_value(MetricsConfig::default()).unwrap();
    let known = known.as_object().unwrap();
    let unknown: Vec<&String> = metrics
        .keys()
        .filter(|key| !known.contains_key(*key))
        .collect();
    assert_eq!(unknown, Vec::<&String>::new());
    let parsed: MetricsConfig = metrics.clone().try_into().unwrap();
    assert_eq!(parsed.disk(), Some(&DiskMode::Percentual));
}

/// The disk mount reaches scripts through the snapshot's config, `/` unless the user sets it.
#[test]
fn test_disk_mount_defaults_to_root_and_reaches_scripts() {
    let default = serde_json::to_value(MetricsConfig::default()).unwrap();
    assert_eq!(default["disk_mount"], "/");
    let home: MetricsConfig =
        serde_json::from_value(serde_json::json!({ "disk_mount": "/home" })).unwrap();
    assert_eq!(serde_json::to_value(home).unwrap()["disk_mount"], "/home");
}

/// The process lists hold 8 processes sorted by CPU unless the user says otherwise.
#[test]
fn test_process_limit_and_sort_default_and_parse() {
    let default = MetricsConfig::default();
    assert_eq!(default.process_limit().value(), 8);
    assert_eq!(default.process_sort(), ProcessSort::Cpu);
    let custom: MetricsConfig =
        serde_json::from_value(serde_json::json!({ "process_limit": 3, "process_sort": "memory" }))
            .unwrap();
    assert_eq!(custom.process_limit().value(), 3);
    assert_eq!(custom.process_sort(), ProcessSort::Memory);
}
