//! The values that can be saved.
use std::collections::BTreeMap;

/// The deepest lists and maps may nest.
const MAX_DEPTH: usize = 16;

/// A saved value: what JSON holds, with whole numbers and floats kept apart.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// No value.
    Null,
    /// A boolean.
    Bool(bool),
    /// A whole number.
    Integer(i64),
    /// A floating-point number, which a store accepts only when it is finite.
    Float(f64),
    /// Text.
    Text(String),
    /// Values in order.
    List(Vec<Self>),
    /// Values by name.
    Map(BTreeMap<String, Self>),
}

/// What keeps a value from being saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flaw {
    /// It nests over [`MAX_DEPTH`] deep.
    TooDeep,
    /// It holds a float that is not finite.
    NotFinite,
}

impl Value {
    /// The first flaw of the value, if it has one.
    pub(super) fn flaw(&self) -> Option<Flaw> {
        self.flaw_within(MAX_DEPTH)
    }

    /// The first flaw of a value that may still nest `room` lists and maps.
    fn flaw_within(&self, room: usize) -> Option<Flaw> {
        match self {
            Self::Float(number) if !number.is_finite() => Some(Flaw::NotFinite),
            Self::List(items) => flaw_of_items(items.iter(), room),
            Self::Map(entries) => flaw_of_items(entries.values(), room),
            _ => None,
        }
    }

    /// The value as JSON. A float that is not finite, which no store holds, becomes null.
    pub(super) fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(flag) => (*flag).into(),
            Self::Integer(number) => (*number).into(),
            Self::Float(number) => (*number).into(),
            Self::Text(text) => text.as_str().into(),
            Self::List(items) => items.iter().map(Self::to_json).collect(),
            Self::Map(entries) => entries
                .iter()
                .map(|(key, value)| (key.clone(), value.to_json()))
                .collect::<serde_json::Map<_, _>>()
                .into(),
        }
    }

    /// The value `json` holds, `None` for a whole number that does not fit an `i64`.
    pub(super) fn from_json(json: serde_json::Value) -> Option<Self> {
        Some(match json {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(flag) => Self::Bool(flag),
            serde_json::Value::Number(number) => from_number(&number)?,
            serde_json::Value::String(text) => Self::Text(text),
            serde_json::Value::Array(items) => Self::List(
                items
                    .into_iter()
                    .map(Self::from_json)
                    .collect::<Option<_>>()?,
            ),
            serde_json::Value::Object(entries) => Self::Map(from_object(entries)?),
        })
    }
}

/// The first flaw among the items of a list or a map that has `room` levels left.
fn flaw_of_items<'a>(mut items: impl Iterator<Item = &'a Value>, room: usize) -> Option<Flaw> {
    let Some(left) = room.checked_sub(1) else {
        return Some(Flaw::TooDeep);
    };
    items.find_map(|item| item.flaw_within(left))
}

/// A number written with a fraction or an exponent is a float, any other a whole number.
fn from_number(number: &serde_json::Number) -> Option<Value> {
    if number.is_f64() {
        return number.as_f64().map(Value::Float);
    }
    number.as_i64().map(Value::Integer)
}

/// The entries of a JSON object as values.
fn from_object(
    entries: serde_json::Map<String, serde_json::Value>,
) -> Option<BTreeMap<String, Value>> {
    entries
        .into_iter()
        .map(|(key, value)| Value::from_json(value).map(|value| (key, value)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `levels` lists, one inside the other, with `inner` in the last.
    fn nested(levels: usize, inner: Value) -> Value {
        (0..levels).fold(inner, |value, _| Value::List(vec![value]))
    }

    #[test]
    fn test_sixteen_levels_are_accepted_and_seventeen_are_not() {
        assert_eq!(nested(16, Value::Integer(1)).flaw(), None);
        assert_eq!(nested(17, Value::Integer(1)).flaw(), Some(Flaw::TooDeep));
        assert_eq!(
            nested(16, Value::Map(BTreeMap::new())).flaw(),
            Some(Flaw::TooDeep)
        );
    }

    #[test]
    fn test_a_number_that_is_not_finite_is_found_however_deep() {
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let flaw = nested(3, Value::Float(number)).flaw();
            assert_eq!(flaw, Some(Flaw::NotFinite), "{number}");
        }
    }

    #[test]
    fn test_a_whole_number_past_i64_is_no_value() {
        let json = serde_json::from_str("18446744073709551615").unwrap();

        assert_eq!(Value::from_json(json), None);
    }
}
