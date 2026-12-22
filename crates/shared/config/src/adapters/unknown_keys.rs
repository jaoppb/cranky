//! Parses `config.toml` and collects the keys no DTO reads, so a typo or an outdated key is
//! reported instead of silently falling back to its default.
//!
//! Tables that are open by design (module options)
//! are flattened into maps, which consume every key they hold, so they report nothing.
use super::deprecated::{self, Deprecated};
use crate::adapters::dto::ConfigDto;
use std::cell::RefCell;
use tracing::warn;

/// The keys of a document that are not read as written: the ones the schema does not know, and the
/// ones it still reads under a deprecated name.
#[derive(Debug, Default)]
pub(super) struct Keys {
    unknown: Vec<String>,
    deprecated: Vec<Deprecated>,
}

impl Keys {
    /// Takes the unknown keys.
    pub(super) fn into_unknown(self) -> Vec<String> {
        self.unknown
    }
}

/// Parses `content` as a config document and returns it with the full path of every key it
/// holds that the schema does not know (for example `metrics.cpu_mode`), sorted, and every
/// deprecated key it still sets.
///
/// # Errors
///
/// Returns the TOML error when `content` is not a valid config document.
pub(super) fn parse(content: &str) -> Result<(ConfigDto, Keys), toml::de::Error> {
    let unknown = RefCell::new(Vec::new());
    let deserializer = toml::de::Deserializer::parse(content)?;
    let dto = serde_ignored::deserialize(deserializer, |path| {
        unknown.borrow_mut().push(readable(&path.to_string()));
    })?;
    let mut unknown = unknown.into_inner();
    unknown.sort();
    let deprecated = deprecated::find(content);
    Ok((
        dto,
        Keys {
            unknown,
            deprecated,
        },
    ))
}

/// `path` without the `?` segments `serde_ignored` puts where a table went through a flattened
/// field, so `modules.?.clock.bogus` reads `modules.clock.bogus`.
fn readable(path: &str) -> String {
    path.split('.')
        .filter(|segment| *segment != "?")
        .collect::<Vec<_>>()
        .join(".")
}

/// Logs a warning for each unknown and each deprecated key of `keys`, naming the file it was
/// found in.
pub(super) fn warn_all(keys: &Keys, source: &str) {
    for key in &keys.unknown {
        log_unknown_key(key, source);
    }
    for key in &keys.deprecated {
        deprecated::log(key, source);
    }
}

/// Logs that `key` of the config `source` is not a known key and is ignored.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unknown_key(key: &str, source: &str) {
    warn!("Unknown key `{key}` in {source} is ignored");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unknown(content: &str) -> Vec<String> {
        parse(content).unwrap().1.into_unknown()
    }

    #[test]
    fn a_top_level_key_is_reported() {
        assert_eq!(unknown("colour = 1\n"), ["colour"]);
    }

    #[test]
    fn a_nested_key_is_reported_with_its_full_path() {
        assert_eq!(
            unknown("[metrics]\ncpu_mode = \"x\"\n[tooltip]\nbogus = 1\n"),
            ["metrics.cpu_mode", "tooltip.bogus"]
        );
    }

    #[test]
    fn an_unknown_key_of_the_stats_table_is_reported() {
        assert_eq!(
            unknown("[stats]\nrecord = true\ninterval_secs = 60\nrecrd = true\n"),
            ["stats.recrd"]
        );
    }

    #[test]
    fn known_keys_report_nothing() {
        let known = "[metrics]\ntemperature_sensor = \"k10temp Tctl\"\n[bar.main]\nsize = 30\n";
        assert_eq!(unknown(known), Vec::<String>::new());
    }

    #[test]
    fn open_tables_report_nothing() {
        let open = "[modules.clock]\nformat = \"x\"\n[bar.main.options]\nfree = true\n";
        assert_eq!(unknown(open), Vec::<String>::new());
    }

    #[test]
    fn invalid_toml_is_an_error() {
        assert!(parse("invalid toml @#$").is_err());
    }
}
