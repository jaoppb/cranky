//! The closed vocabularies of a `[bar.<name>]` table and the values built from them.
use serde::Deserialize;

pub use cranky_primitives::{BarName, Edge};

/// Where a bar shorter than its edge sits along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarAlign {
    /// At the start of the edge.
    Start,
    /// Centred; the default.
    #[default]
    Center,
    /// At the end of the edge.
    End,
}

/// The layer-shell layer a bar is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarLayer {
    /// Below everything.
    Background,
    /// Above the background, below windows.
    Bottom,
    /// Above windows; the default.
    #[default]
    Top,
    /// Above everything else.
    Overlay,
}

/// How a bar takes keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardMode {
    /// Never; the default.
    #[default]
    None,
    /// When the user focuses it.
    OnDemand,
    /// Takes every key while shown.
    Exclusive,
}

/// Where a surface takes the pointer; what it does not take reaches what lies beneath.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputMode {
    /// All of it; the default.
    #[default]
    Surface,
    /// Only where something is painted.
    Drawn,
    /// Nowhere.
    None,
}

/// What closes a bar that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DismissTrigger {
    /// The Escape key.
    Escape,
    /// A pointer press outside the bar, on its output, that reaches no cranky bar.
    ClickOutside,
    /// A pointer press on another cranky surface of the output, which still gets the press.
    #[serde(alias = "click_other_surface")]
    ClickOtherBar,
}

/// Whether a bar reserves its space on the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Exclusivity {
    /// It reserves an exclusive zone; the default.
    #[default]
    Reserved,
    /// It overlaps what is below.
    Free,
}

impl From<bool> for Exclusivity {
    fn from(reserved: bool) -> Self {
        if reserved { Self::Reserved } else { Self::Free }
    }
}

/// Whether a bar is shown when cranky starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Visibility {
    /// Shown; the default.
    #[default]
    Shown,
    /// Hidden until a command or module shows it.
    Hidden,
}

/// The thickness of a bar, across its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarSize {
    /// A fixed number of logical pixels, at least 1.
    Pixels(u32),
    /// Fit to the content.
    Auto,
}

impl BarSize {
    /// The thickness a bar gets when `size` is not set, in logical pixels.
    pub(crate) const fn default_pixels() -> u32 {
        30
    }
}

impl Default for BarSize {
    fn default() -> Self {
        Self::Pixels(Self::default_pixels())
    }
}

/// The extent of a bar along its edge.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BarLength {
    /// The whole edge; the default.
    #[default]
    Fill,
    /// A fixed number of logical pixels, at least 1.
    Pixels(u32),
    /// A percentage of the output, 1 to 100.
    Percent(f32),
}

/// Output-name patterns a bar is limited to: globs, `!` negating; never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorPatterns(Vec<String>);

impl MonitorPatterns {
    /// Wraps `patterns`, or `None` when the list is empty.
    #[must_use]
    pub fn new(patterns: Vec<String>) -> Option<Self> {
        if patterns.is_empty() {
            None
        } else {
            Some(Self(patterns))
        }
    }

    /// The patterns as written.
    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    /// Whether the output called `output` passes: no `!` pattern matches it, and either there is
    /// no positive pattern or one matches. `*` stands for any run of characters and `?` for
    /// exactly one; everything else is literal and case-sensitive.
    #[must_use]
    pub fn accepts(&self, output: &str) -> bool {
        let name: Vec<char> = output.chars().collect();
        let matches = |pattern: &str| glob_matches(&pattern.chars().collect::<Vec<_>>(), &name);
        let (negated, positive): (Vec<&String>, Vec<&String>) =
            self.0.iter().partition(|pattern| pattern.starts_with('!'));
        let vetoed = negated
            .iter()
            .any(|pattern| matches(pattern.trim_start_matches('!')));
        !vetoed && (positive.is_empty() || positive.iter().any(|pattern| matches(pattern)))
    }
}

/// Whether `output` passes a bar's `monitors`; `None`, the key left unset, accepts every output.
#[must_use]
pub fn accepts_output(patterns: Option<&MonitorPatterns>, output: &str) -> bool {
    patterns.is_none_or(|monitors| monitors.accepts(output))
}

/// Whether `pattern`, with `*` and `?` wildcards, matches the whole of `text`.
fn glob_matches(pattern: &[char], text: &[char]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some(('*', rest)) => {
            glob_matches(rest, text)
                || text
                    .split_first()
                    .is_some_and(|(_, tail)| glob_matches(pattern, tail))
        }
        Some((expected, rest)) => text.split_first().is_some_and(|(actual, tail)| {
            (*expected == '?' || expected == actual) && glob_matches(rest, tail)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patterns(list: &[&str]) -> MonitorPatterns {
        MonitorPatterns::new(list.iter().map(|pattern| (*pattern).to_string()).collect())
            .expect("not empty")
    }

    #[test]
    fn a_glob_picks_the_outputs_it_names() {
        let monitors = patterns(&["DP-*"]);
        assert!(monitors.accepts("DP-1"));
        assert!(monitors.accepts("DP-"));
        assert!(!monitors.accepts("eDP-1"));
        assert!(!monitors.accepts("HDMI-A-1"));
    }

    #[test]
    fn a_negation_vetoes_an_output_a_positive_pattern_accepts() {
        let monitors = patterns(&["DP-*", "!DP-3"]);
        assert!(monitors.accepts("DP-1"));
        assert!(!monitors.accepts("DP-3"));
    }

    #[test]
    fn only_negations_accept_every_other_output() {
        let monitors = patterns(&["!eDP-1"]);
        assert!(!monitors.accepts("eDP-1"));
        assert!(monitors.accepts("DP-1"));
    }

    #[test]
    fn a_question_mark_is_exactly_one_character() {
        let monitors = patterns(&["DP-?"]);
        assert!(monitors.accepts("DP-1"));
        assert!(!monitors.accepts("DP-"));
        assert!(!monitors.accepts("DP-12"));
    }

    #[test]
    fn matching_is_literal_and_case_sensitive() {
        let monitors = patterns(&["dp-1", "a.c"]);
        assert!(!monitors.accepts("DP-1"));
        assert!(monitors.accepts("a.c"));
        assert!(!monitors.accepts("abc"));
    }

    #[test]
    fn a_star_in_the_middle_backtracks() {
        let monitors = patterns(&["*-A-*"]);
        assert!(monitors.accepts("HDMI-A-2"));
        assert!(!monitors.accepts("HDMI-B-2"));
    }

    #[test]
    fn unset_monitors_accept_every_output() {
        assert!(accepts_output(None, "anything"));
        assert!(!accepts_output(Some(&patterns(&["DP-1"])), "DP-2"));
    }
}
