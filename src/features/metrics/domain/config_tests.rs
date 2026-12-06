//! Tests of the `[metrics]` table: the keys `MetricsConfig` reads and their defaults.
use super::config::{DiskMode, MetricsConfig};

/// Every key of the bundled `config.toml`'s `[metrics]` table is one `MetricsConfig` reads, so
/// the example never sets a key the sampler silently ignores.
#[test]
fn test_the_bundled_config_sets_only_metrics_keys_the_sampler_reads() {
    let source = crate::shared::embedded::config::source();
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
