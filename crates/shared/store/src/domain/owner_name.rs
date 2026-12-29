//! The name data is grouped under.
use super::OwnerNameError;
use cranky_env::domain::InstanceName;

/// The longest owner name, in characters.
const MAX_CHARS: usize = 64;

/// The name of an owner of saved data, which is safe to name a file with: a module's script name,
/// or one Cranky reserves for itself, starting with `cranky.`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OwnerName(String);

impl OwnerName {
    /// Checks `name`: 1 to 64 of the characters an instance name allows.
    ///
    /// # Errors
    ///
    /// Returns an [`OwnerNameError`] for a name that is too long or cannot name a file.
    pub fn parse(name: &str) -> Result<Self, OwnerNameError> {
        if name.chars().count() > MAX_CHARS {
            return Err(OwnerNameError::TooLong(name.to_string()));
        }
        InstanceName::parse(name)
            .map(|_| Self(name.to_string()))
            .map_err(|_| OwnerNameError::Invalid(name.to_string()))
    }

    /// The owner of what the notification service saves, a name no script may use.
    #[must_use]
    pub fn notifications() -> Self {
        Self("cranky.notifications".to_string())
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_name_that_can_name_a_file_is_accepted() {
        for name in ["clock", "cranky.notifications", "a-b_c.9", &"a".repeat(64)] {
            assert_eq!(OwnerName::parse(name).unwrap().as_str(), name);
        }
    }

    #[test]
    fn test_the_notification_owner_is_a_reserved_name_that_parses() {
        let parsed = OwnerName::parse("cranky.notifications").unwrap();

        assert_eq!(OwnerName::notifications(), parsed);
    }

    #[test]
    fn test_a_name_that_could_leave_the_folder_is_refused() {
        for name in ["", ".", "..", "a/b", "a b", "é"] {
            let refused = OwnerName::parse(name);
            assert!(matches!(refused, Err(OwnerNameError::Invalid(_))), "{name}");
        }
    }

    #[test]
    fn test_a_name_over_64_characters_is_refused() {
        let refused = OwnerName::parse(&"a".repeat(65));

        assert!(matches!(refused, Err(OwnerNameError::TooLong(_))));
    }
}
