//! The call of a script function a click, scroll or slider change makes, and the values a script
//! binds to it with `ui.action.call`.
use cranky_primitives::FunctionName;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// A finite number a script bound to a call, which is why two of them can be compared whole.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ScriptNumber(f64);

impl Eq for ScriptNumber {}

impl ScriptNumber {
    /// The number `value`, or `None` when it is not finite.
    #[must_use]
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    /// The number as a float.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.0
    }
}

impl<'de> Deserialize<'de> for ScriptNumber {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        Self::new(value).ok_or_else(|| serde::de::Error::custom("a bound number must be finite"))
    }
}

/// One value a script bound to a call: what a Lua or Rhai value becomes in the action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScriptValue {
    /// Lua `nil`, Rhai `()`.
    Nil,
    /// A boolean.
    Bool(bool),
    /// A whole number, which stays an integer in the engines that have them.
    Integer(i64),
    /// A finite floating-point number.
    Number(ScriptNumber),
    /// A string.
    Text(String),
    /// An array, or a table of consecutive integer keys.
    List(Vec<Self>),
    /// A map, or a table of string keys.
    Map(BTreeMap<String, Self>),
}

/// The script function an action calls and the values bound to it, which it receives before the
/// ones the runtime passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCall {
    function: FunctionName,
    bound: Vec<ScriptValue>,
}

impl ScriptCall {
    /// The call of `function` with nothing bound.
    #[must_use]
    pub const fn new(function: FunctionName) -> Self {
        Self {
            function,
            bound: Vec::new(),
        }
    }

    /// The call of `function` with `bound` as its first arguments.
    #[must_use]
    pub const fn with_bound(function: FunctionName, bound: Vec<ScriptValue>) -> Self {
        Self { function, bound }
    }

    /// The function to call.
    #[must_use]
    pub const fn function(&self) -> &FunctionName {
        &self.function
    }

    /// The values bound to the call, in the order the script gave them.
    #[must_use]
    pub fn bound(&self) -> &[ScriptValue] {
        &self.bound
    }
}

impl From<FunctionName> for ScriptCall {
    fn from(function: FunctionName) -> Self {
        Self::new(function)
    }
}

/// How a call is written: a function name alone, or a table with the values bound to it.
#[derive(Deserialize)]
#[serde(untagged)]
enum ScriptCallRepr {
    Name(FunctionName),
    Bound {
        function: FunctionName,
        #[serde(default)]
        args: Vec<ScriptValue>,
    },
}

impl<'de> Deserialize<'de> for ScriptCall {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match ScriptCallRepr::deserialize(deserializer)? {
            ScriptCallRepr::Name(function) => Self::new(function),
            ScriptCallRepr::Bound { function, args } => Self::with_bound(function, args),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_is_not_finite_is_refused() {
        assert!(ScriptNumber::new(f64::NAN).is_none());
        assert!(ScriptNumber::new(f64::INFINITY).is_none());
        assert_eq!(ScriptNumber::new(1.5).map(ScriptNumber::value), Some(1.5));
    }

    #[test]
    fn a_call_is_read_from_a_bare_name() {
        let call: ScriptCall = serde_json::from_str("\"step\"").expect("a name is a call");
        assert_eq!(call, ScriptCall::new(FunctionName::new("step")));
    }

    #[test]
    fn a_call_is_read_with_its_bound_values_in_order() {
        let json = r#"{"function":"pick","args":[{"Text":"DP-1"},"Nil",{"Number":2.0}]}"#;
        let call: ScriptCall = serde_json::from_str(json).expect("a bound call");
        assert_eq!(call.function().as_str(), "pick");
        assert_eq!(
            call.bound(),
            [
                ScriptValue::Text("DP-1".to_owned()),
                ScriptValue::Nil,
                ScriptValue::Number(ScriptNumber::new(2.0).expect("finite")),
            ]
        );
    }
}
