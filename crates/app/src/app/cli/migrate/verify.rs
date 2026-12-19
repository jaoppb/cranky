//! The check that a migration changed no bar: the migrated text is loaded as the bar loads it, and
//! must resolve to the bar the `[root]` of the original described.
//!
//! The loader no longer reads `[root]`, so the original is read here by a small private shape of
//! the keys `[root]` had, turned into the `[bar.main]` table they stood for, and loaded the same
//! way. Nothing else reads `[root]`.

use super::error::MigrateError;
use cranky_config::adapters::dto::ConfigDto;
use cranky_config::domain::{BarsConfig, Config};
use cranky_config::ports::FontValidatorPort;
use serde::Deserialize;
use toml::{Table, Value};

/// A validator that accepts every font family, since a migration moves keys and never reads one.
struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// The parts of a config file the `[root]` migration depends on.
#[derive(Deserialize)]
struct Legacy {
    root: LegacyRoot,
    animation: Option<Value>,
}

/// The keys `[root]` had: the rest are the options handed to the bar's script.
#[derive(Deserialize)]
struct LegacyRoot {
    #[serde(default = "default_name")]
    name: String,
    #[serde(default = "default_height")]
    height: u32,
    margin: Option<Value>,
    unfocused: Option<LegacyUnfocused>,
    /// Accepted and dropped: nothing ever read it.
    #[serde(rename = "vertical_alignment")]
    _vertical_alignment: Option<Value>,
    #[serde(flatten)]
    options: Table,
}

/// The `[root.unfocused]` keys that became a rule.
#[derive(Deserialize)]
struct LegacyUnfocused {
    height: Option<u32>,
    margin: Option<Value>,
}

fn default_name() -> String {
    "bar".to_owned()
}

const fn default_height() -> u32 {
    30
}

impl Legacy {
    /// The config document with the `[bar.main]` that `[root]` stood for, in place of it.
    fn into_bar_main(self) -> Table {
        let root = self.root;
        let mut main = Table::new();
        main.insert("module".into(), Value::String(root.name));
        main.insert("size".into(), Value::Integer(i64::from(root.height)));
        main.extend(root.margin.map(|margin| ("margin".to_owned(), margin)));
        if !root.options.is_empty() {
            main.insert("options".into(), Value::Table(root.options));
        }
        if let Some(rule) = root.unfocused.and_then(LegacyUnfocused::into_rule) {
            main.insert("rule".into(), Value::Array(vec![Value::Table(rule)]));
        }
        let mut document = Table::new();
        document.insert(
            "bar".into(),
            Value::Table(Table::from_iter([("main".to_owned(), Value::Table(main))])),
        );
        document.extend(
            self.animation
                .map(|animation| ("animation".to_owned(), animation)),
        );
        document
    }
}

impl LegacyUnfocused {
    /// The rule for a monitor without focus, or `None` when `[root.unfocused]` sets nothing.
    fn into_rule(self) -> Option<Table> {
        if self.height.is_none() && self.margin.is_none() {
            return None;
        }
        let mut rule = Table::new();
        rule.insert("focused".into(), Value::Boolean(false));
        rule.extend(
            self.height
                .map(|height| ("size".to_owned(), Value::Integer(i64::from(height)))),
        );
        rule.extend(self.margin.map(|margin| ("margin".to_owned(), margin)));
        Some(rule)
    }
}

/// Loads a config document as the bar loads it, and returns the bars it declares.
fn bars_of(dto: Result<ConfigDto, String>) -> Result<BarsConfig, String> {
    let config: Config = dto?.into_domain(&AnyFont).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    Ok(config.bars().clone())
}

/// The bars the `[root]` of `original` described.
fn bars_before(original: &str) -> Result<BarsConfig, String> {
    let legacy: Legacy = toml::from_str(original).map_err(|error| error.to_string())?;
    let dto = Value::Table(legacy.into_bar_main())
        .try_into::<ConfigDto>()
        .map_err(|error| error.to_string());
    bars_of(dto)
}

/// The bars `migrated` declares.
fn bars_after(migrated: &str) -> Result<BarsConfig, String> {
    bars_of(toml::from_str(migrated).map_err(|error| error.to_string()))
}

/// Checks that `migrated` resolves to the bar the `[root]` of `original` described.
///
/// # Errors
///
/// Returns [`MigrateError::Invalid`] when `original` does not load, and
/// [`MigrateError::Mismatch`] when `migrated` does not load or resolves to other bars.
pub(super) fn same_bars(original: &str, migrated: &str) -> Result<(), MigrateError> {
    let before = bars_before(original).map_err(MigrateError::Invalid)?;
    let after = bars_after(migrated).map_err(MigrateError::Mismatch)?;
    if before == after {
        return Ok(());
    }
    Err(MigrateError::Mismatch("the bars differ".to_owned()))
}
