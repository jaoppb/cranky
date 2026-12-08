//! The name of a bar, which every module instance carries in its key.
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

/// A bar name that is empty, too long, uses other characters or starts with `-` or `_`.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
#[error(
    "bar name \"{name}\" must be 1 to 32 characters of A-Z a-z 0-9 _ -, starting with a letter or digit"
)]
pub struct InvalidBarName {
    name: String,
}

impl InvalidBarName {
    /// The name as written.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Name of a bar, the `<name>` of `[bar.<name>]`; a CLI argument, a protocol value, a key of
/// `signals.bars` and the first half of every module instance's `<bar>/<module>` name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BarName(String);

impl BarName {
    /// The name of the bar a config without `[bar.*]` gets.
    #[must_use]
    pub fn main() -> Self {
        Self("main".to_string())
    }

    /// Wraps `name` when it is 1 to 32 characters of `[A-Za-z0-9_-]` starting with a letter or
    /// digit.
    ///
    /// # Errors
    ///
    /// Returns `InvalidBarName` otherwise.
    pub fn new(name: &str) -> Result<Self, InvalidBarName> {
        let allowed =
            |character: char| character.is_ascii_alphanumeric() || "_-".contains(character);
        let starts_well = name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric());
        if starts_well && name.len() <= 32 && name.chars().all(allowed) {
            return Ok(Self(name.to_string()));
        }
        Err(InvalidBarName {
            name: name.to_string(),
        })
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BarName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_to_thirty_two_characters_starting_with_a_letter_or_digit() {
        let long = "a".repeat(32);
        for name in ["main", "a", "9lives", "side_bar-2", long.as_str()] {
            assert!(BarName::new(name).is_ok(), "{name}");
        }
        for name in ["", "_x", "-x", "a b", "a.b", "é", &"a".repeat(33)] {
            let error = BarName::new(name).expect_err(name);
            assert_eq!(error.name(), name);
        }
    }

    #[test]
    fn main_is_the_default_bar_name() {
        assert_eq!(BarName::main().as_str(), "main");
        assert_eq!(BarName::main().to_string(), "main");
    }
}
