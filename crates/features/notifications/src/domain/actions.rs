//! The actions of a notification, out of the flat list an app sends.
use super::text;
use cranky_events::state::notifications::NotificationAction;
use std::collections::HashSet;

/// The most actions kept of one notification.
const MAX_ACTIONS: usize = 16;
/// The longest key kept; a longer one is not the app's once cut, so its action is dropped.
const MAX_KEY_BYTES: usize = 256;

/// The actions of `flat`, which is `key, label, key, label, ...`: the first 16 whose key is
/// neither empty, over 256 bytes nor already taken, each label cleaned.
pub(super) fn paired(flat: Vec<String>) -> Vec<NotificationAction> {
    let mut words = flat.into_iter();
    let mut taken = HashSet::new();
    std::iter::from_fn(|| Some((words.next()?, words.next()?)))
        .filter(|(key, _)| !key.is_empty() && key.len() <= MAX_KEY_BYTES)
        .filter(|(key, _)| taken.insert(key.clone()))
        .take(MAX_ACTIONS)
        .map(|(key, label)| NotificationAction::new(key, text::line(&label)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(keys: &[&str]) -> Vec<String> {
        keys.iter()
            .flat_map(|key| [(*key).to_owned(), format!("do {key}")])
            .collect()
    }

    fn keys(actions: &[NotificationAction]) -> Vec<&str> {
        actions.iter().map(NotificationAction::key).collect()
    }

    fn numbered(count: usize) -> Vec<String> {
        (0..count).map(|number| format!("key{number}")).collect()
    }

    #[test]
    fn test_pairs_come_out_in_order_with_the_default_one() {
        let actions = paired(flat(&["default", "reply"]));
        assert_eq!(keys(&actions), ["default", "reply"]);
        assert_eq!(actions[0].label(), "do default");
    }

    #[test]
    fn test_the_seventeenth_pair_is_dropped() {
        let many = numbered(17);
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(keys(&paired(flat(&many))), many[..16]);
    }

    #[test]
    fn test_a_dropped_pair_takes_none_of_the_sixteen_places() {
        let long = "k".repeat(257);
        let good = numbered(16);
        let mut all = vec!["", long.as_str(), good[0].as_str()];
        all.extend(good.iter().map(String::as_str));
        assert_eq!(keys(&paired(flat(&all))), good);
    }

    #[test]
    fn test_a_trailing_key_with_no_label_is_dropped() {
        let mut list = flat(&["open"]);
        list.push("alone".into());
        assert_eq!(keys(&paired(list)), ["open"]);
    }

    #[test]
    fn test_a_label_is_cut_and_a_key_of_256_bytes_passes_whole() {
        let key = "k".repeat(256);
        let actions = paired(vec![key.clone(), format!("a\nb{}", "l".repeat(300))]);
        assert_eq!(actions[0].key(), key);
        assert_eq!(actions[0].label().len(), 256);
        assert!(actions[0].label().starts_with("a b"));
    }
}
