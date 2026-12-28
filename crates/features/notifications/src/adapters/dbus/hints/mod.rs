//! The hints of a notification that Cranky reads, taken leniently: one of another type counts as
//! not sent.
mod value;

use std::collections::HashMap;

use cranky_events::state::notifications::Urgency;
use cranky_images::domain::source::{ImageSrc, Location};

use crate::adapters::pictures::{Source, Sources};
use crate::domain::incoming::{Incoming, Lifetime, Residency};
pub(super) use value::Hint;

/// The hints that name a tag, the first one that holds a string winning.
pub(super) const TAG_HINTS: [&str; 2] = ["x-canonical-private-synchronous", "x-dunst-stack-tag"];

/// The hints of the content picture, the first one that loads winning.
const IMAGE_HINTS: [&str; 4] = ["image-data", "image_data", "image-path", "image_path"];

/// `incoming` as `hints` qualify it.
pub(super) fn applied(incoming: Incoming, hints: &HashMap<String, Hint>) -> Incoming {
    let integer = |name: &str| hints.get(name).and_then(integer);
    let incoming = incoming
        .with_urgency(urgency(integer("urgency")))
        .with_lifetime(lifetime(hints.get("transient")))
        .with_residency(residency(hints.get("resident")));
    let incoming = match integer("value") {
        Some(value) => incoming.with_value(saturated(value)),
        None => incoming,
    };
    match tag(hints) {
        Some(tag) => incoming.with_tag(tag),
        None => incoming,
    }
}

/// Where the pictures may come from: the image hints for the content picture, and `app_icon`,
/// `icon_data`, then the `desktop-entry` name for the app's icon. The pixels are moved out of
/// `hints`.
pub(super) fn sources(app_icon: &str, hints: &mut HashMap<String, Hint>) -> Sources {
    let image = IMAGE_HINTS
        .iter()
        .filter_map(|name| hints.remove(*name).and_then(source))
        .collect();
    let desktop = hints.remove("desktop-entry").and_then(|hint| match hint {
        Hint::Text(entry) if is_name(&entry) => Some(Source::Name(entry)),
        _ => None,
    });
    let icon = [
        named(app_icon),
        hints.remove("icon_data").and_then(source),
        desktop,
    ];
    Sources {
        image,
        icon: icon.into_iter().flatten().collect(),
    }
}

fn source(hint: Hint) -> Option<Source> {
    match hint {
        Hint::Pixels(pixels) => Some(Source::Pixels(pixels)),
        Hint::Text(text) => named(&text),
        _ => None,
    }
}

/// An absolute path, a `file://` URL or an icon name; every other scheme and a relative path
/// are refused.
fn named(text: &str) -> Option<Source> {
    if text.starts_with('/') {
        return Some(Source::File(text.into()));
    }
    if text.starts_with("file://") {
        return match ImageSrc::new(text).location() {
            Ok(Location::File(path)) => Some(Source::File(path)),
            _ => None,
        };
    }
    is_name(text).then(|| Source::Name(text.to_owned()))
}

/// Whether `text` can be the name of a theme icon.
fn is_name(text: &str) -> bool {
    !text.is_empty() && !text.contains(['/', ':']) && !text.contains("..")
}

/// The value of a hint of any integer type.
const fn integer(hint: &Hint) -> Option<i64> {
    match *hint {
        Hint::Integer(number) => Some(number),
        _ => None,
    }
}

const fn urgency(level: Option<i64>) -> Urgency {
    match level {
        Some(0) => Urgency::Low,
        Some(2) => Urgency::Critical,
        _ => Urgency::Normal,
    }
}

/// Whether the hint is true, or an integer other than 0.
fn set(hint: Option<&Hint>) -> bool {
    hint.is_some_and(|hint| match *hint {
        Hint::Switch(set) => set,
        _ => integer(hint).is_some_and(|number| number != 0),
    })
}

fn residency(hint: Option<&Hint>) -> Residency {
    if set(hint) {
        Residency::Resident
    } else {
        Residency::Passing
    }
}

fn lifetime(hint: Option<&Hint>) -> Lifetime {
    if set(hint) {
        Lifetime::Transient
    } else {
        Lifetime::Kept
    }
}

/// `value` held to what an `i32` can say.
fn saturated(value: i64) -> i32 {
    let held = value.clamp(i32::MIN.into(), i32::MAX.into());
    i32::try_from(held).unwrap_or_default()
}

fn tag(hints: &HashMap<String, Hint>) -> Option<String> {
    TAG_HINTS.iter().find_map(|name| match hints.get(*name) {
        Some(Hint::Text(tag)) => Some(tag.clone()),
        _ => None,
    })
}

#[cfg(test)]
mod tests;
