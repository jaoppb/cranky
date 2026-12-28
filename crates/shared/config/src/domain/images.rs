//! The `[images]` table of `config.toml`: how large a picture may be and how many `ui.image`
//! sources are kept.
use serde::Deserialize;

/// The lowest and highest `max_side` the table accepts.
const SIDE: (u64, u64) = (128, 2048);
/// The lowest and highest `max_source_mib` the table accepts.
const SOURCE_MIB: (u64, u64) = (1, 64);
/// The lowest and highest `cache_entries` the table accepts.
const ENTRIES: (u64, u64) = (8, 128);
/// The most memory, in MiB, that `cache_entries` pictures of `max_side` may take.
const BUDGET_MIB: u64 = 512;

const DEFAULT_SIDE: u32 = 512;
const DEFAULT_SOURCE_MIB: u64 = 16;
const DEFAULT_ENTRIES: usize = 32;

/// Why the `[images]` table is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImagesError {
    /// A key is not a whole number inside its bounds.
    #[error("images.{key} is {value}, it must be from {min} to {max}")]
    OutOfRange {
        /// The key of the table.
        key: &'static str,
        /// What it was set to.
        value: serde_json::Number,
        /// The lowest value accepted.
        min: u64,
        /// The highest value accepted.
        max: u64,
    },
    /// The kept pictures could take more memory than is allowed.
    #[error(
        "images.cache_entries = {entries} with images.max_side = {side} can take {needed} MiB, \
         cache_entries \u{d7} max_side\u{b2} \u{d7} 4 bytes must be at most {BUDGET_MIB} MiB"
    )]
    OverBudget {
        /// The `cache_entries` asked for.
        entries: usize,
        /// The `max_side` asked for.
        side: u32,
        /// The memory, in MiB, they can take.
        needed: u64,
    },
}

/// The `[images]` table as it is written.
#[derive(Deserialize)]
struct ImagesTable {
    max_side: Option<serde_json::Number>,
    max_source_mib: Option<serde_json::Number>,
    cache_entries: Option<serde_json::Number>,
}

/// The `[images]` table: how large a picture may be and how many are kept.
///
/// `max_side` is the longest side in pixels a picture keeps (512 by default, from 128 to 2048),
/// `max_source_mib` the largest source read (16 MiB, from 1 to 64) and `cache_entries` how many
/// `ui.image` sources are kept (32, from 8 to 128). The entries at that side may take 512 MiB at
/// most.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(try_from = "ImagesTable")]
pub struct ImagesConfig {
    max_side: u32,
    max_source_mib: u64,
    cache_entries: usize,
}

impl ImagesConfig {
    /// The longest side, in pixels, a decoded picture keeps.
    #[must_use]
    pub const fn max_side(&self) -> u32 {
        self.max_side
    }

    /// The largest source, in bytes, that is read.
    #[must_use]
    pub const fn max_source_bytes(&self) -> u64 {
        self.max_source_mib.saturating_mul(1024 * 1024)
    }

    /// How many `ui.image` sources are kept.
    #[must_use]
    pub const fn cache_entries(&self) -> usize {
        self.cache_entries
    }

    /// This table, refused when its entries at its side are over the budget.
    fn within_budget(self) -> Result<Self, ImagesError> {
        let side = u64::from(self.max_side);
        let entries = u64::try_from(self.cache_entries).unwrap_or(u64::MAX);
        let bytes = side
            .saturating_mul(side)
            .saturating_mul(4)
            .saturating_mul(entries);
        if bytes <= BUDGET_MIB.saturating_mul(1024 * 1024) {
            return Ok(self);
        }
        Err(ImagesError::OverBudget {
            entries: self.cache_entries,
            side: self.max_side,
            needed: bytes.div_ceil(1024 * 1024),
        })
    }
}

impl Default for ImagesConfig {
    fn default() -> Self {
        Self {
            max_side: DEFAULT_SIDE,
            max_source_mib: DEFAULT_SOURCE_MIB,
            cache_entries: DEFAULT_ENTRIES,
        }
    }
}

impl TryFrom<ImagesTable> for ImagesConfig {
    type Error = ImagesError;

    fn try_from(table: ImagesTable) -> Result<Self, Self::Error> {
        let defaults = Self::default();
        let side = bounded("max_side", table.max_side, SIDE)?;
        let mib = bounded("max_source_mib", table.max_source_mib, SOURCE_MIB)?;
        let entries = bounded("cache_entries", table.cache_entries, ENTRIES)?;
        Self {
            max_side: side
                .and_then(|side| u32::try_from(side).ok())
                .unwrap_or(defaults.max_side),
            max_source_mib: mib.unwrap_or(defaults.max_source_mib),
            cache_entries: entries
                .and_then(|entries| usize::try_from(entries).ok())
                .unwrap_or(defaults.cache_entries),
        }
        .within_budget()
    }
}

/// The value of `key`, if the table sets it, refused outside `min` to `max`.
fn bounded(
    key: &'static str,
    number: Option<serde_json::Number>,
    (min, max): (u64, u64),
) -> Result<Option<u64>, ImagesError> {
    number
        .map(|value| match value.as_u64() {
            Some(found) if (min..=max).contains(&found) => Ok(found),
            _ => Err(ImagesError::OutOfRange {
                key,
                value,
                min,
                max,
            }),
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(content: &str) -> Result<ImagesConfig, toml::de::Error> {
        toml::from_str(content)
    }

    fn refusal(content: &str) -> String {
        parse(content).unwrap_err().to_string()
    }

    #[test]
    fn an_empty_table_is_512_px_16_mib_and_32_entries() {
        let images = parse("").unwrap();
        assert_eq!(images.max_side(), 512);
        assert_eq!(images.max_source_bytes(), 16 * 1024 * 1024);
        assert_eq!(images.cache_entries(), 32);
        assert_eq!(images, ImagesConfig::default());
    }

    #[test]
    fn every_key_is_read_at_both_of_its_bounds() {
        let low = parse("max_side = 128\nmax_source_mib = 1\ncache_entries = 8").unwrap();
        assert_eq!(
            (low.max_side(), low.max_source_bytes(), low.cache_entries()),
            (128, 1024 * 1024, 8)
        );
        let high = parse("max_side = 1024\nmax_source_mib = 64\ncache_entries = 128").unwrap();
        assert_eq!(
            (
                high.max_side(),
                high.max_source_bytes(),
                high.cache_entries()
            ),
            (1024, 64 * 1024 * 1024, 128)
        );
        assert_eq!(parse("max_side = 2048").unwrap().max_side(), 2048);
    }

    #[test]
    fn a_value_out_of_bounds_names_its_key_and_the_bounds() {
        for (key, value, bounds) in [
            ("max_side", "127", "128 to 2048"),
            ("max_side", "2049", "128 to 2048"),
            ("max_source_mib", "0", "1 to 64"),
            ("max_source_mib", "65", "1 to 64"),
            ("cache_entries", "7", "8 to 128"),
            ("cache_entries", "129", "8 to 128"),
            ("cache_entries", "-8", "8 to 128"),
            ("max_side", "512.5", "128 to 2048"),
        ] {
            let error = refusal(&format!("{key} = {value}"));
            assert!(
                error.contains(&format!("images.{key} is {value}")),
                "{error}"
            );
            assert!(error.contains(bounds), "{error}");
        }
    }

    #[test]
    fn entries_at_the_side_may_take_512_mib_and_no_more() {
        assert!(parse("max_side = 2048\ncache_entries = 32").is_ok());
        assert!(parse("max_side = 1024\ncache_entries = 128").is_ok());
        for content in [
            "max_side = 2048\ncache_entries = 33",
            "max_side = 1025\ncache_entries = 128",
        ] {
            let error = refusal(content);
            assert!(error.contains("images.cache_entries"), "{error}");
            assert!(error.contains("images.max_side"), "{error}");
            assert!(error.contains("512 MiB"), "{error}");
        }
    }
}
