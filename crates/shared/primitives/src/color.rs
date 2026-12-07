//! Colors and the paints (solid or gradient) parsed from style and config strings.
use serde::{Deserialize, Deserializer};
use thiserror::Error;

/// An 8-bit-per-channel RGBA color, serialised with the keys `r`, `g`, `b` and `a`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Color {
    #[serde(rename = "r")]
    red: u8,
    #[serde(rename = "g")]
    green: u8,
    #[serde(rename = "b")]
    blue: u8,
    #[serde(rename = "a")]
    alpha: u8,
}

impl Color {
    /// Builds an opaque color from its red, green and blue channels.
    #[must_use]
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: 255,
        }
    }

    /// This color with its alpha channel replaced: straight (not premultiplied), 255 is opaque.
    #[must_use]
    pub const fn with_alpha(mut self, alpha: u8) -> Self {
        self.alpha = alpha;
        self
    }

    /// The red channel, straight (not premultiplied).
    #[must_use]
    pub const fn red(self) -> u8 {
        self.red
    }

    /// The green channel, straight (not premultiplied).
    #[must_use]
    pub const fn green(self) -> u8 {
        self.green
    }

    /// The blue channel, straight (not premultiplied).
    #[must_use]
    pub const fn blue(self) -> u8 {
        self.blue
    }

    /// The alpha channel, straight (not premultiplied); 255 is opaque.
    #[must_use]
    pub const fn alpha(self) -> u8 {
        self.alpha
    }
}

/// A paint for fills, borders and text: one color, or a linear gradient.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawingColor {
    /// A single uniform color.
    Solid(Color),
    /// A linear gradient through two or more evenly spread colors, at an angle in degrees.
    Gradient(Vec<Color>, f32),
}

impl Default for DrawingColor {
    fn default() -> Self {
        Self::Solid(Color::rgb(0, 0, 0))
    }
}

impl<'de> Deserialize<'de> for DrawingColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

impl DrawingColor {
    /// Parses a drawing color from a string.
    ///
    /// # Errors
    ///
    /// Returns `ColorError` if input is empty, no colors found, invalid format, or invalid angle.
    pub fn parse(input: &str) -> Result<Self, ColorError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(ColorError::Empty);
        }

        let tokens = tokenize(input);
        if tokens.is_empty() {
            return Err(ColorError::NoColors(input.to_string()));
        }

        let (colors, angle) = split_colors_and_angle(&tokens)?;

        if colors.is_empty() {
            return Err(ColorError::NoColors(input.to_string()));
        }

        if colors.len() > 1 {
            Ok(Self::Gradient(colors, angle))
        } else if let Some(color) = colors.into_iter().next() {
            Ok(Self::Solid(color))
        } else {
            Err(ColorError::NoColors(input.to_string()))
        }
    }
}

/// The colors of `tokens` and the angle the last one may give in degrees (0 when it does not),
/// or the error for the first token that is neither.
fn split_colors_and_angle(tokens: &[String]) -> Result<(Vec<Color>, f32), ColorError> {
    let mut colors = Vec::new();
    let mut angle = 0.0;

    for (index, token) in tokens.iter().enumerate() {
        if let Some(color) = parse_single_color(token) {
            colors.push(color);
        } else if index == tokens.len().saturating_sub(1) && tokens.len() > 1 {
            let angle_str = token.strip_suffix("deg").unwrap_or(token);
            angle = angle_str
                .parse::<f32>()
                .map_err(|_| ColorError::InvalidAngle(token.clone()))?;
        } else {
            return Err(ColorError::InvalidFormat(token.clone()));
        }
    }
    Ok((colors, angle))
}

/// Why a CSS color or gradient string could not be parsed.
#[derive(Error, Debug, PartialEq, Eq)]
pub enum ColorError {
    /// The string is empty.
    #[error("Empty color string")]
    Empty,
    /// The string holds no color at all; carries the input.
    #[error("No colors found in input '{0}'")]
    NoColors(String),
    /// A token is neither a color nor a trailing angle; carries the token.
    #[error("Invalid color format: '{0}'")]
    InvalidFormat(String),
    /// The trailing angle is not a number of degrees; carries the token.
    #[error("Invalid angle value: '{0}'")]
    InvalidAngle(String),
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current_token = String::new();
    let mut in_parens: u32 = 0;

    for character in input.chars() {
        if character == '(' {
            in_parens = in_parens.saturating_add(1);
            current_token.push(character);
        } else if character == ')' {
            in_parens = in_parens.saturating_sub(1);
            current_token.push(character);
        } else if character.is_whitespace() && in_parens == 0 {
            end_token(&mut tokens, &mut current_token);
        } else {
            current_token.push(character);
        }
    }
    end_token(&mut tokens, &mut current_token);
    tokens
}

/// Moves `token` onto the end of `tokens` and leaves it empty, unless it is already empty.
fn end_token(tokens: &mut Vec<String>, token: &mut String) {
    if !token.is_empty() {
        tokens.push(std::mem::take(token));
    }
}

fn parse_single_color(input: &str) -> Option<Color> {
    parse_css_rgba(input)
        .or_else(|| parse_css_rgb(input))
        .or_else(|| parse_rgba_hex(input))
        .or_else(|| parse_rgb_hex(input))
        .or_else(|| parse_hex(input))
}

fn parse_rgba_hex(input: &str) -> Option<Color> {
    let content = input.strip_prefix("rgba(")?.strip_suffix(')')?;
    if content.len() == 8 {
        let red = u8::from_str_radix(content.get(0..2)?, 16).ok()?;
        let green = u8::from_str_radix(content.get(2..4)?, 16).ok()?;
        let blue = u8::from_str_radix(content.get(4..6)?, 16).ok()?;
        let alpha = u8::from_str_radix(content.get(6..8)?, 16).ok()?;
        return Some(Color::rgb(red, green, blue).with_alpha(alpha));
    }
    None
}

fn parse_rgb_hex(input: &str) -> Option<Color> {
    let content = input.strip_prefix("rgb(")?.strip_suffix(')')?;
    if content.len() == 6 {
        let red = u8::from_str_radix(content.get(0..2)?, 16).ok()?;
        let green = u8::from_str_radix(content.get(2..4)?, 16).ok()?;
        let blue = u8::from_str_radix(content.get(4..6)?, 16).ok()?;
        return Some(Color::rgb(red, green, blue));
    }
    None
}

fn parse_hex(input: &str) -> Option<Color> {
    let hex = input.strip_prefix('#')?;
    match hex.len() {
        6 => rgb_from_hex_digits(hex),
        8 => rgba_from_hex_digits(hex),
        _ => None,
    }
}

/// The opaque color whose red, green and blue are the hex pairs at the start of `hex`.
fn rgb_from_hex_digits(hex: &str) -> Option<Color> {
    let red = u8::from_str_radix(hex.get(0..2)?, 16).ok()?;
    let green = u8::from_str_radix(hex.get(2..4)?, 16).ok()?;
    let blue = u8::from_str_radix(hex.get(4..6)?, 16).ok()?;
    Some(Color::rgb(red, green, blue))
}

/// The color whose red, green, blue and alpha are the hex pairs at the start of `hex`.
fn rgba_from_hex_digits(hex: &str) -> Option<Color> {
    let color = rgb_from_hex_digits(hex)?;
    let alpha = u8::from_str_radix(hex.get(6..8)?, 16).ok()?;
    Some(color.with_alpha(alpha))
}

fn parse_css_rgb(input: &str) -> Option<Color> {
    let content = input.strip_prefix("rgb(")?.strip_suffix(')')?;
    let mut parts = content.split(',').map(str::trim);
    let red_str = parts.next()?;
    let green_str = parts.next()?;
    let blue_str = parts.next()?;
    if parts.next().is_none() {
        let red = red_str.parse::<u8>().ok()?;
        let green = green_str.parse::<u8>().ok()?;
        let blue = blue_str.parse::<u8>().ok()?;
        return Some(Color::rgb(red, green, blue));
    }
    None
}

fn parse_css_rgba(input: &str) -> Option<Color> {
    let content = input.strip_prefix("rgba(")?.strip_suffix(')')?;
    let mut parts = content.split(',').map(str::trim);
    let red_str = parts.next()?;
    let green_str = parts.next()?;
    let blue_str = parts.next()?;
    let alpha_str = parts.next()?;
    if parts.next().is_none() {
        let red = red_str.parse::<u8>().ok()?;
        let green = green_str.parse::<u8>().ok()?;
        let blue = blue_str.parse::<u8>().ok()?;
        let alpha_f = alpha_str.parse::<f32>().ok()?;
        let alpha =
            u8::try_from(crate::numeric::f32_to_u32((alpha_f * 255.0).round())).unwrap_or(255);
        return Some(Color::rgb(red, green, blue).with_alpha(alpha));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_new() {
        let color = Color::rgb(1, 2, 3).with_alpha(4);
        assert_eq!(color.red(), 1);
        assert_eq!(color.green(), 2);
        assert_eq!(color.blue(), 3);
        assert_eq!(color.alpha(), 4);
    }

    #[test]
    fn test_parse_hex() {
        let color = DrawingColor::parse("#ff0000").unwrap();
        assert_eq!(color, DrawingColor::Solid(Color::rgb(255, 0, 0)));

        let color = DrawingColor::parse("#00ff00ff").unwrap();
        assert_eq!(color, DrawingColor::Solid(Color::rgb(0, 255, 0)));
    }

    #[test]
    fn test_parse_rgb_rgba() {
        let color = DrawingColor::parse("rgb(ffffff)").unwrap();
        assert_eq!(color, DrawingColor::Solid(Color::rgb(255, 255, 255)));

        let color = DrawingColor::parse("rgba(00000080)").unwrap();
        assert_eq!(
            color,
            DrawingColor::Solid(Color::rgb(0, 0, 0).with_alpha(128))
        );
    }

    #[test]
    fn test_parse_css_rgb_rgba() {
        let color = DrawingColor::parse("rgb(255, 128, 0)").unwrap();
        assert_eq!(color, DrawingColor::Solid(Color::rgb(255, 128, 0)));

        let color = DrawingColor::parse("rgba(255, 128, 0, 0.5)").unwrap();
        assert_eq!(
            color,
            DrawingColor::Solid(Color::rgb(255, 128, 0).with_alpha(128))
        );
    }

    #[test]
    fn test_parse_gradient() {
        let color = DrawingColor::parse("#ff0000 #00ff00 90deg").unwrap();
        if let DrawingColor::Gradient(colors, angle) = color {
            assert_eq!(colors.len(), 2);
            assert_eq!(colors[0], Color::rgb(255, 0, 0));
            assert_eq!(colors[1], Color::rgb(0, 255, 0));
            assert!((angle - 90.0).abs() < f32::EPSILON);
        } else {
            panic!("Expected gradient");
        }
    }

    #[test]
    fn test_parse_errors() {
        assert_eq!(DrawingColor::parse("  "), Err(ColorError::Empty));
        assert!(DrawingColor::parse("not-a-color").is_err());
        assert!(matches!(
            DrawingColor::parse("#ff0000 #00ff00 invalid"),
            Err(ColorError::InvalidAngle(_))
        ));
    }

    #[test]
    fn test_tokenize() {
        let tokens = tokenize("rgb(255, 255, 255) #000");
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0], "rgb(255, 255, 255)");
    }

    #[test]
    fn test_tokenize_drops_leading_repeated_and_trailing_whitespace() {
        assert_eq!(
            tokenize("  #fff \t  rgb(1, 2, 3)   90deg  "),
            ["#fff", "rgb(1, 2, 3)", "90deg"]
        );
        assert_eq!(tokenize(" \t "), Vec::<String>::new());
    }

    #[test]
    fn test_parse_hex_rejects_digits_that_are_not_hex() {
        for input in [
            "#gg0000",
            "#00gg00",
            "#0000gg",
            "#aé000",
            "#gg000000",
            "#00gg0000",
            "#0000gg00",
            "#000000gg",
            "#aé00000",
        ] {
            assert_eq!(
                DrawingColor::parse(input),
                Err(ColorError::InvalidFormat(input.to_string())),
                "{input}"
            );
        }
    }

    #[test]
    fn test_parse_hex_rejects_lengths_other_than_six_or_eight() {
        for input in ["#12345", "#1234567", "#123456789"] {
            assert_eq!(
                DrawingColor::parse(input),
                Err(ColorError::InvalidFormat(input.to_string())),
                "{input}"
            );
        }
    }

    #[test]
    fn test_parse_hex_reads_the_alpha_of_eight_digits() {
        let color = DrawingColor::parse("#11223344").unwrap();
        assert_eq!(
            color,
            DrawingColor::Solid(Color::rgb(0x11, 0x22, 0x33).with_alpha(0x44))
        );
    }

    #[test]
    fn test_parse_gradient_without_an_angle_runs_at_zero_degrees() {
        let color = DrawingColor::parse("#ff0000 #00ff00").unwrap();
        assert_eq!(
            color,
            DrawingColor::Gradient(vec![Color::rgb(255, 0, 0), Color::rgb(0, 255, 0)], 0.0)
        );
    }
}
