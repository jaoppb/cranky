//! The check that a migration changed no bar: both texts are loaded as the bar loads them and
//! must resolve to the same bars.

use super::error::MigrateError;
use cranky_config::adapters::dto::ConfigDto;
use cranky_config::domain::{BarsConfig, Config};
use cranky_config::ports::FontValidatorPort;

/// A validator that accepts every font family, since a migration moves keys and never reads one.
struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// Loads `text` as `config.toml`, and returns the bars it declares.
fn bars_of(text: &str) -> Result<BarsConfig, String> {
    let dto: ConfigDto = toml::from_str(text).map_err(|error| error.to_string())?;
    let config: Config = dto.into_domain(&AnyFont).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    Ok(config.bars().clone())
}

/// Checks that `migrated` resolves to the bars `original` does.
///
/// # Errors
///
/// Returns [`MigrateError::Invalid`] when `original` does not load, and
/// [`MigrateError::Mismatch`] when `migrated` does not load or resolves to other bars.
pub(super) fn same_bars(original: &str, migrated: &str) -> Result<(), MigrateError> {
    let before = bars_of(original).map_err(MigrateError::Invalid)?;
    let after = bars_of(migrated).map_err(MigrateError::Mismatch)?;
    if before.is_same_as(&after) {
        return Ok(());
    }
    Err(MigrateError::Mismatch("the bars differ".to_owned()))
}
