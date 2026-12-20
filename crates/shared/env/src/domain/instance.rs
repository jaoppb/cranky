//! The name of a running bar, which names its control socket.
use std::fmt;

/// Why a string is not an instance name.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InstanceNameError {
    /// The name is empty.
    #[error("an instance name cannot be empty")]
    Empty,
    /// The name holds a character outside `[A-Za-z0-9._-]`; carries it.
    #[error("an instance name allows only letters, digits, '.', '_' and '-', not {0:?}")]
    InvalidCharacter(char),
    /// The name is `.` or `..`, which cannot name a folder; carries it.
    #[error("{0:?} cannot be an instance name")]
    Reserved(String),
}

/// The name of a bar started without `--instance`.
const DEFAULT: &str = "default";

/// A name made only of `[A-Za-z0-9._-]`, other than `.` and `..`, so it is safe to use as a file
/// or folder name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceName(String);

impl InstanceName {
    /// Checks `name` against the allowed characters.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceNameError::Empty`] for an empty name,
    /// [`InstanceNameError::InvalidCharacter`] for the first character not allowed and
    /// [`InstanceNameError::Reserved`] for `.` and `..`.
    pub fn parse(name: &str) -> Result<Self, InstanceNameError> {
        if name.is_empty() {
            return Err(InstanceNameError::Empty);
        }
        if let Some(character) = name.chars().find(|character| !is_allowed(*character)) {
            return Err(InstanceNameError::InvalidCharacter(character));
        }
        if matches!(name, "." | "..") {
            return Err(InstanceNameError::Reserved(name.to_string()));
        }
        Ok(Self(name.to_string()))
    }

    /// The name of a bar started without `--instance`: `default`.
    #[must_use]
    pub fn unnamed() -> Self {
        Self(DEFAULT.to_string())
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InstanceName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

const fn is_allowed(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_accepts_every_allowed_character() {
        let name = InstanceName::parse("wayland-1.dev_A9").unwrap();
        assert_eq!(name.as_str(), "wayland-1.dev_A9");
        assert_eq!(name.to_string(), "wayland-1.dev_A9");
    }

    #[test]
    fn test_parse_rejects_the_dot_names_but_not_names_containing_dots() {
        assert_eq!(
            InstanceName::parse("."),
            Err(InstanceNameError::Reserved(".".to_string()))
        );
        assert_eq!(
            InstanceName::parse(".."),
            Err(InstanceNameError::Reserved("..".to_string()))
        );
        assert_eq!(InstanceName::parse("a.b").unwrap().as_str(), "a.b");
        assert_eq!(InstanceName::parse("...").unwrap().as_str(), "...");
    }

    #[test]
    fn test_the_unnamed_instance_is_a_valid_name() {
        let unnamed = InstanceName::unnamed();
        assert_eq!(unnamed.as_str(), "default");
        assert_eq!(InstanceName::parse(unnamed.as_str()), Ok(unnamed));
    }

    #[test]
    fn test_parse_rejects_an_empty_name() {
        assert_eq!(InstanceName::parse(""), Err(InstanceNameError::Empty));
    }

    #[test]
    fn test_parse_rejects_the_first_character_outside_the_set() {
        assert_eq!(
            InstanceName::parse("ok/../x"),
            Err(InstanceNameError::InvalidCharacter('/'))
        );
        assert_eq!(
            InstanceName::parse("a b"),
            Err(InstanceNameError::InvalidCharacter(' '))
        );
        assert_eq!(
            InstanceName::parse("é"),
            Err(InstanceNameError::InvalidCharacter('é'))
        );
    }
}
