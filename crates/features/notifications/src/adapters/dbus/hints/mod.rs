//! The hints of a notification that Cranky reads, taken leniently: one of another type counts as
//! not sent.
use std::collections::HashMap;

use cranky_events::state::notifications::Urgency;
use zbus::{OwnedVariant, Variant};

use crate::domain::incoming::{Incoming, Lifetime, Residency};

/// The hints that name a tag, the first one that holds a string winning.
pub(super) const TAG_HINTS: [&str; 2] = ["x-canonical-private-synchronous", "x-dunst-stack-tag"];

/// `incoming` as `hints` qualify it.
pub(super) fn applied(incoming: Incoming, hints: &HashMap<String, OwnedVariant>) -> Incoming {
    let integer = |name: &str| hints.get(name).and_then(|hint| integer(hint));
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

/// The value of a hint of any integer type.
fn integer(hint: &Variant<'_>) -> Option<i64> {
    match *hint {
        Variant::U8(number) => Some(number.into()),
        Variant::I16(number) => Some(number.into()),
        Variant::U16(number) => Some(number.into()),
        Variant::I32(number) => Some(number.into()),
        Variant::U32(number) => Some(number.into()),
        Variant::I64(number) => Some(number),
        Variant::U64(number) => Some(i64::try_from(number).unwrap_or(i64::MAX)),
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
fn set(hint: Option<&OwnedVariant>) -> bool {
    hint.is_some_and(|hint| match **hint {
        Variant::Bool(set) => set,
        _ => integer(hint).is_some_and(|number| number != 0),
    })
}

fn residency(hint: Option<&OwnedVariant>) -> Residency {
    if set(hint) {
        Residency::Resident
    } else {
        Residency::Passing
    }
}

fn lifetime(hint: Option<&OwnedVariant>) -> Lifetime {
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

fn tag(hints: &HashMap<String, OwnedVariant>) -> Option<String> {
    TAG_HINTS
        .iter()
        .find_map(|name| match hints.get(*name).map(|hint| &**hint) {
            Some(Variant::Str(tag)) => Some(tag.to_string()),
            _ => None,
        })
}

#[cfg(test)]
mod tests;
