//! The ways a `[bar.<name>]` table, or a leftover `[root]`, can be invalid.
use thiserror::Error;

/// One validation rule a bar configuration broke; a load reports every one it finds.
#[derive(Error, Debug, Clone, PartialEq)]
pub enum BarConfigError {
    /// The bar name is empty, too long, uses other characters or starts with `-` or `_`.
    #[error(
        "bar name \"{name}\" must be 1 to 32 characters of A-Z a-z 0-9 _ -, starting with a letter or digit"
    )]
    InvalidName {
        /// The name as written.
        name: String,
    },
    /// `size` is neither a whole number of pixels nor `"auto"`.
    #[error("bar \"{bar}\": size must be a number of pixels or \"auto\", not {value}")]
    InvalidSize {
        /// The bar.
        bar: String,
        /// What `size` was set to, as written.
        value: String,
    },
    /// `length` is neither `"fill"`, a number of pixels nor a percentage such as `"60%"`.
    #[error(
        "bar \"{bar}\": length must be \"fill\", a number of pixels or a percentage, not {value}"
    )]
    InvalidLength {
        /// The bar.
        bar: String,
        /// What `length` was set to, as written.
        value: String,
    },
    /// `size` or a pixel `length` is below 1.
    #[error("bar \"{bar}\": {key} must be at least 1 pixel")]
    BelowOnePixel {
        /// The bar.
        bar: String,
        /// `size` or `length`.
        key: &'static str,
    },
    /// A percentage `length` is outside 1 to 100.
    #[error("bar \"{bar}\": a percentage length must be between 1% and 100%, not {percent}%")]
    PercentOutOfRange {
        /// The bar.
        bar: String,
        /// The percentage.
        percent: f32,
    },
    /// `monitors` is an empty list, which no output could match.
    #[error("bar \"{bar}\": monitors must not be empty; leave it unset to match every monitor")]
    EmptyMonitors {
        /// The bar.
        bar: String,
    },
    /// `escape` in `dismiss` while `keyboard = "none"`, so the bar never gets the key.
    #[error("bar \"{bar}\": \"escape\" in dismiss needs keyboard = \"on_demand\" or \"exclusive\"")]
    EscapeNeedsKeyboard {
        /// The bar.
        bar: String,
    },
    /// `keyboard = "exclusive"` without `escape`: the bar would take every key with no way out.
    #[error("bar \"{bar}\": keyboard = \"exclusive\" needs \"escape\" in dismiss")]
    ExclusiveNeedsEscape {
        /// The bar.
        bar: String,
    },
    /// A rule states neither `monitors` nor `focused`, so it would apply everywhere.
    #[error("bar \"{bar}\": rule {index} states no condition; set monitors or focused")]
    RuleWithoutCondition {
        /// The bar.
        bar: String,
        /// The rule's place in the file, from 1.
        index: usize,
    },
    /// A rule sets a key that is not per monitor.
    #[error("bar \"{bar}\": rule {index} cannot set {key}: {reason}")]
    RuleKeyNotOverridable {
        /// The bar.
        bar: String,
        /// The rule's place in the file, from 1.
        index: usize,
        /// The key.
        key: &'static str,
        /// Why a rule cannot set it.
        reason: &'static str,
    },
    /// A rule breaks a cross-key rule when applied over the bar alone.
    #[error("bar \"{bar}\": rule {index} on its own is invalid: {reason}")]
    RuleInvalidAlone {
        /// The bar.
        bar: String,
        /// The rule's place in the file, from 1.
        index: usize,
        /// The rule it breaks.
        reason: String,
    },
    /// The rules together break a cross-key rule when applied over the bar.
    #[error("bar \"{bar}\": the rules together are invalid: {reason}")]
    RuleInvalidMerged {
        /// The bar.
        bar: String,
        /// The rule it breaks.
        reason: String,
    },
    /// `behavior` is set under `[bar.<name>.popup]`, though it is an exclusivity rule across bars.
    #[error("bar \"{bar}\": popup.behavior is global and cannot be set per bar")]
    PopupBehaviorOverridden {
        /// The bar.
        bar: String,
    },
    /// A popup table sets `embed`, the removed name of `paint`.
    #[error("`{table}.embed` is no longer read: use `paint`; `cranky config migrate` rewrites it")]
    PopupEmbedRemoved {
        /// The table, as a dotted path with the rules counted from 0.
        table: String,
    },
    /// A popup table sets the removed `embed` beside `paint`, which `config migrate` refuses.
    #[error("`{table}.embed` is no longer read: remove it, `paint` is already set")]
    PopupEmbedBesidePaint {
        /// The table, as a dotted path with the rules counted from 0.
        table: String,
    },
    /// `[bar.<name>.popup]` has a key other than `offset` or `paint`, or a value of the wrong kind.
    #[error("bar \"{bar}\": invalid popup table: {reason}")]
    InvalidPopup {
        /// The bar.
        bar: String,
        /// What is wrong with the table.
        reason: String,
    },
    /// The animation tables, laid over each other for this bar, are invalid.
    #[error("bar \"{bar}\": invalid animation: {error}")]
    InvalidAnimation {
        /// The bar.
        bar: String,
        /// What is wrong with the table.
        error: super::animation::AnimationError,
    },
    /// The top-level `[animation]` table is invalid.
    #[error("[animation]: {0}")]
    InvalidRootAnimation(super::animation::AnimationError),
    /// The config has a `[root]` table, which is no longer read.
    #[error("[root] is no longer read: run `cranky config migrate` to rewrite it as [bar.main]")]
    RootRemoved,
}

impl From<cranky_primitives::InvalidBarName> for BarConfigError {
    fn from(error: cranky_primitives::InvalidBarName) -> Self {
        Self::InvalidName {
            name: error.name().to_string(),
        }
    }
}
