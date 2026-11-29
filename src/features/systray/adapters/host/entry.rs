//! The entries a watcher lists for its items.
use crate::features::systray::domain::{Destination, ObjectPath, SystrayAddress};

/// Where the item a watcher lists as `entry` lives: `<bus name>/<object path>`, or a bare bus
/// name for an item at `/StatusNotifierItem`. `None` when the entry names no bus name.
pub(super) fn entry_address(entry: &str) -> Option<SystrayAddress> {
    let (destination, path) = entry.split_once('/').map_or_else(
        || (entry, "/StatusNotifierItem".to_string()),
        |(name, rest)| (name, format!("/{rest}")),
    );
    if destination.is_empty() {
        return None;
    }
    Some(SystrayAddress::new(
        Destination::new(destination),
        ObjectPath::new(path),
    ))
}

#[cfg(test)]
mod tests {
    use super::entry_address;

    /// The destination and object path `entry` stands for.
    fn parts(entry: &str) -> Option<(String, String)> {
        entry_address(entry).map(|address| {
            (
                address.destination().as_str().to_string(),
                address.path().as_str().to_string(),
            )
        })
    }

    #[test]
    fn test_entry_with_a_path_splits_at_the_first_slash() {
        let expected = Some((":1.7".to_string(), "/org/ayatana/item".to_string()));
        assert_eq!(parts(":1.7/org/ayatana/item"), expected);
    }

    #[test]
    fn test_entry_of_a_bare_bus_name_is_at_the_default_path() {
        let expected = Some((
            "org.kde.item-1".to_string(),
            "/StatusNotifierItem".to_string(),
        ));
        assert_eq!(parts("org.kde.item-1"), expected);
    }

    #[test]
    fn test_entry_without_a_bus_name_is_rejected() {
        assert_eq!(parts("/StatusNotifierItem"), None);
        assert_eq!(parts(""), None);
    }
}
