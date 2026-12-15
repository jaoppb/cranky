//! Node tags (the element names CSS selects, such as `flex` and `text`) and the string a text node
//! shows.
use serde::{Deserialize, Serialize};

/// The kind of element a node is, as a style sheet selects it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeTag {
    /// A flex container.
    Flex,
    /// A grid container.
    Grid,
    /// A text node.
    Text,
    /// A progress bar.
    Progress,
    /// A slider: a progress bar the pointer sets.
    Slider,
    /// A rect.
    Rect,
    /// An image.
    Image,
    /// An embedded module.
    Module,
}

impl NodeTag {
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Flex => "flex",
            Self::Grid => "grid",
            Self::Text => "text",
            Self::Progress => "progress",
            Self::Slider => "slider",
            Self::Rect => "rect",
            Self::Image => "image",
            Self::Module => "module",
        }
    }
}

impl std::fmt::Display for NodeTag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The string a text node displays, kept exactly as the script gave it; a number reads as the
/// string Rust writes for it (`5`, `1.5`) and any other value is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(transparent)]
pub struct TextContent {
    text: String,
}

impl TextContent {
    /// Wraps a script's string as text content, unchanged.
    #[must_use]
    pub const fn new(text: String) -> Self {
        Self { text }
    }

    /// The tag as a script and a style sheet spell it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// Reads text content from a string or a number.
struct TextVisitor;

impl serde::de::Visitor<'_> for TextVisitor {
    type Value = TextContent;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(TEXT_EXPECTED)
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<TextContent, E> {
        Ok(TextContent::from(value))
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<TextContent, E> {
        Ok(TextContent::new(value.to_string()))
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<TextContent, E> {
        Ok(TextContent::new(value.to_string()))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<TextContent, E> {
        Ok(TextContent::new(value.to_string()))
    }
}

/// What a text node's value must be, as the error of a refused value says it.
pub const TEXT_EXPECTED: &str = "a string or a number";

impl<'de> Deserialize<'de> for TextContent {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(TextVisitor)
    }
}

impl std::str::FromStr for TextContent {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::new(s.to_string()))
    }
}

impl From<&str> for TextContent {
    fn from(text: &str) -> Self {
        Self::new(text.to_string())
    }
}

impl From<String> for TextContent {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl std::fmt::Display for TextContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_content() {
        let text = TextContent::new("Hello World".to_string());
        assert_eq!(text.as_str(), "Hello World");
        assert_eq!(text.to_string(), "Hello World");
    }

    #[test]
    fn test_text_content_reads_a_string_or_a_number_and_nothing_else() {
        let read = |json: &str| serde_json::from_str::<TextContent>(json);
        assert_eq!(read("\"hi\"").unwrap().as_str(), "hi");
        assert_eq!(read("5").unwrap().as_str(), "5");
        assert_eq!(read("-5").unwrap().as_str(), "-5");
        assert_eq!(read("1.5").unwrap().as_str(), "1.5");
        assert!(read("true").is_err());
        assert!(read("null").is_err());
        assert!(read("[1]").is_err());
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl NodeTag {
        #[must_use]
        pub(crate) const fn is_container(self) -> bool {
            matches!(self, Self::Flex | Self::Grid)
        }

        #[must_use]
        pub(crate) const fn is_leaf(self) -> bool {
            !self.is_container()
        }
    }
}
