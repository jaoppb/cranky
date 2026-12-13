//! Validated names a script or module hands to the styling layer: classes, element ids and
//! stylesheet names.

use super::errors::StylingError;
use serde::{Deserialize, Serialize};

/// One class an element carries, matched by `.name` selectors; always a valid CSS identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct ClassName(String);

impl ClassName {
    /// Creates a new `ClassName`.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidClassName` if name is empty or contains invalid characters.
    pub fn new(name: impl Into<String>) -> Result<Self, StylingError> {
        let class_name = name.into();
        if class_name.is_empty() {
            return Err(StylingError::InvalidClassName(class_name));
        }
        let Some(first) = class_name.chars().next() else {
            return Err(StylingError::InvalidClassName(class_name));
        };
        if !first.is_ascii_alphabetic() && first != '_' && first != '-' {
            return Err(StylingError::InvalidClassName(class_name));
        }
        if !class_name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        }) {
            return Err(StylingError::InvalidClassName(class_name));
        }
        Ok(Self(class_name))
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ClassName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl<'de> Deserialize<'de> for ClassName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let class_name = String::deserialize(deserializer)?;
        Self::new(class_name).map_err(serde::de::Error::custom)
    }
}

/// The classes of one element, in the order the script listed them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize)]
pub struct ClassNameList(Vec<ClassName>);

impl ClassNameList {
    /// Parses a space-separated string of class names.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidClassName` if any class name is invalid.
    pub fn parse(classes: &str) -> Result<Self, StylingError> {
        let mut list = Vec::new();
        for item in classes.split_whitespace() {
            list.push(ClassName::new(item)?);
        }
        Ok(Self(list))
    }

    /// Parses `classes` like [`Self::parse`], but drops a string that does not parse, with a
    /// logged warning, instead of returning the error.
    #[must_use]
    pub fn parse_lenient(classes: &str) -> Option<Self> {
        Self::parse(classes)
            .map_err(|_| log_classes_dropped(&format!("{classes:?}")))
            .ok()
    }

    /// Wraps classes that are already validated, without parsing a string.
    #[must_use]
    pub const fn new(list: Vec<ClassName>) -> Self {
        Self(list)
    }

    #[must_use]
    pub(crate) fn as_slice(&self) -> &[ClassName] {
        &self.0
    }

    /// The class names in order.
    pub fn iter(&self) -> std::slice::Iter<'_, ClassName> {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a ClassNameList {
    type Item = &'a ClassName;
    type IntoIter = std::slice::Iter<'a, ClassName>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The two shapes a script writes the classes of an element in: one space-separated string or a
/// list of names.
#[derive(Deserialize)]
#[serde(untagged)]
enum ClassRepr {
    Str(String),
    List(Vec<String>),
}

impl ClassRepr {
    /// The classes as the strict parse reads them.
    fn parse(&self) -> Result<ClassNameList, StylingError> {
        match self {
            Self::Str(text) => ClassNameList::parse(text),
            Self::List(list) => list
                .iter()
                .map(ClassName::new)
                .collect::<Result<Vec<_>, _>>()
                .map(ClassNameList),
        }
    }

    /// The classes as the script wrote them, for a message.
    fn written(&self) -> String {
        match self {
            Self::Str(text) => format!("{text:?}"),
            Self::List(list) => format!("{list:?}"),
        }
    }
}

impl<'de> Deserialize<'de> for ClassNameList {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        ClassRepr::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// Reads the `class` of a node a script built, dropping classes that do not parse with a logged
/// warning, as the Lua adapter does for its class strings, instead of failing the whole node.
pub(crate) fn deserialize_lenient_classes<'de, D>(
    deserializer: D,
) -> Result<Option<ClassNameList>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(repr) = Option::<ClassRepr>::deserialize(deserializer)? else {
        return Ok(None);
    };
    Ok(repr
        .parse()
        .map_err(|_| log_classes_dropped(&repr.written()))
        .ok())
}

/// Logs the invalid classes `written` that were dropped from a node.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_classes_dropped(written: &str) {
    tracing::warn!("Invalid class names {written} dropped: the node renders without classes");
}

/// An element's id, matched by `#id` selectors; always a valid CSS identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct ElementId(String);

impl ElementId {
    /// Creates a new `ElementId`.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidElementId` if id is empty or contains invalid characters.
    pub fn new(id: impl Into<String>) -> Result<Self, StylingError> {
        let element_id = id.into();
        if element_id.is_empty() {
            return Err(StylingError::InvalidElementId(element_id));
        }
        let Some(first) = element_id.chars().next() else {
            return Err(StylingError::InvalidElementId(element_id));
        };
        if !first.is_ascii_alphabetic() && first != '_' {
            return Err(StylingError::InvalidElementId(element_id));
        }
        if !element_id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        }) {
            return Err(StylingError::InvalidElementId(element_id));
        }
        Ok(Self(element_id))
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ElementId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl<'de> Deserialize<'de> for ElementId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let element_id = String::deserialize(deserializer)?;
        Self::new(element_id).map_err(serde::de::Error::custom)
    }
}

/// Names a stylesheet file without its `.css` extension; restricted to alphanumerics, `-` and
/// `_`, so it can never escape the styles directories.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StyleSheetName(String);

impl StyleSheetName {
    /// Creates a new `StyleSheetName`.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidStyleSheetName` if name is empty, contains path separators, `.css` extension, or invalid characters.
    pub fn new(name: impl Into<String>) -> Result<Self, StylingError> {
        let stylesheet_name = name.into();
        if stylesheet_name.is_empty() {
            return Err(StylingError::InvalidStyleSheetName(stylesheet_name));
        }
        if stylesheet_name.contains('/')
            || stylesheet_name.contains('\\')
            || stylesheet_name.contains("..")
            || std::path::Path::new(&stylesheet_name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("css"))
        {
            return Err(StylingError::InvalidStyleSheetName(stylesheet_name));
        }
        if !stylesheet_name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        }) {
            return Err(StylingError::InvalidStyleSheetName(stylesheet_name));
        }
        Ok(Self(stylesheet_name))
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for StyleSheetName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod class_name_tests {
    use super::*;

    #[test]
    fn test_class_name_validation() {
        assert!(ClassName::new("workspace-btn").is_ok());
        assert!(ClassName::new("_active").is_ok());
        assert!(ClassName::new("item1").is_ok());
        assert!(ClassName::new("").is_err());
        assert!(ClassName::new("123item").is_err());
        assert!(ClassName::new("btn.active").is_err());
        assert!(ClassName::new("btn active").is_err());
    }

    #[test]
    fn test_class_name_list_deserializes_from_a_string_or_a_list() {
        let expected = ClassNameList::new(vec![
            ClassName::new("item").unwrap(),
            ClassName::new("active").unwrap(),
        ]);
        let from_list: ClassNameList = serde_json::from_str(r#"["item", "active"]"#).unwrap();
        let from_string: ClassNameList = serde_json::from_str(r#""item active""#).unwrap();
        let empty: ClassNameList = serde_json::from_str("[]").unwrap();

        assert_eq!(from_list, expected);
        assert_eq!(from_string, expected);
        assert_eq!(empty, ClassNameList::default());
    }

    #[test]
    fn test_class_name_list_rejects_an_invalid_listed_class() {
        let error = serde_json::from_str::<ClassNameList>(r#"["item", "1bad"]"#).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("Invalid class name '1bad': must be a valid CSS identifier"),
            "{error}"
        );
    }
}

#[cfg(test)]
mod element_id_tests {
    use super::*;

    #[test]
    fn test_element_id_validation() {
        assert!(ElementId::new("hour-main").is_ok());
        assert!(ElementId::new("ws_1").is_ok());
        assert!(ElementId::new("").is_err());
        assert!(ElementId::new("1ws").is_err());
        assert!(ElementId::new("#ws").is_err());
    }
}

#[cfg(test)]
mod stylesheet_name_tests {
    use super::*;

    #[test]
    fn test_stylesheet_name_validation() {
        assert!(StyleSheetName::new("base").is_ok());
        assert!(StyleSheetName::new("hour_style-1").is_ok());
        assert_eq!(
            StyleSheetName::new("").unwrap_err(),
            StylingError::InvalidStyleSheetName(String::new())
        );
        assert!(StyleSheetName::new("base.css").is_err());
        assert!(StyleSheetName::new("../base").is_err());
        assert!(StyleSheetName::new("styles/base").is_err());
        assert!(StyleSheetName::new("base name").is_err());
    }
}
