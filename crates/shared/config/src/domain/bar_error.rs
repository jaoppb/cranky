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
    #[error("{}: size must be a number of pixels or \"auto\", not {value}", table_of(.bar))]
    InvalidSize {
        /// The bar.
        bar: String,
        /// What `size` was set to, as written.
        value: String,
    },
    /// `length` is neither `"fill"`, a number of pixels nor a percentage such as `"60%"`.
    #[error("{}: length must be \"fill\", a number of pixels or a percentage, not {value}", table_of(.bar))]
    InvalidLength {
        /// The bar.
        bar: String,
        /// What `length` was set to, as written.
        value: String,
    },
    /// `size` or a pixel `length` is below 1.
    #[error("{}: {key} must be at least 1 pixel", table_of(.bar))]
    BelowOnePixel {
        /// The bar.
        bar: String,
        /// `size` or `length`.
        key: &'static str,
    },
    /// A percentage `length` is outside 1 to 100.
    #[error("{}: a percentage {key} must be between 1% and 100%, not {percent}%", table_of(.bar))]
    PercentOutOfRange {
        /// The bar.
        bar: String,
        /// `length`, `width` or `height`.
        key: &'static str,
        /// The percentage.
        percent: f32,
    },
    /// `width` or `height` is neither `"fill"`, `"auto"`, a number of pixels nor a percentage.
    #[error("{}: {key} must be \"fill\", \"auto\", a number of pixels or a percentage, not {value}", table_of(.bar))]
    InvalidExtent {
        /// The surface.
        bar: String,
        /// `width` or `height`.
        key: &'static str,
        /// What it was set to, as written.
        value: String,
    },
    /// `width` and `height` are both `"auto"`, which nothing would size.
    #[error("{}: width and height cannot both be \"auto\"", table_of(.bar))]
    BothAuto {
        /// The surface.
        bar: String,
    },
    /// A surface at the centre reserves space, which no edge could give it.
    #[error("{}: exclusive = true needs an edge, and anchor = \"center\" touches none", table_of(.bar))]
    ExclusiveAtCentre {
        /// The surface.
        bar: String,
    },
    /// A surface that fills the axis across its edge reserves space, which would be all of it.
    #[error("{}: exclusive = true cannot reserve a \"fill\" thickness", table_of(.bar))]
    ExclusiveAcrossFill {
        /// The surface.
        bar: String,
    },
    /// `edge` names no side of the surface's corner, or the surface is not at a corner.
    #[error("{}: edge must name one of the two edges of a corner anchor", table_of(.bar))]
    EdgeNotOnCorner {
        /// The surface.
        bar: String,
    },
    /// A key of the other spelling: a `[bar]` key in a surface, or the reverse.
    #[error("{}: {key} is a key of [{table}.<name>]", table_of(.bar))]
    ForeignKey {
        /// The surface or bar.
        bar: String,
        /// The key.
        key: &'static str,
        /// The table that has it, `bar` or `surface`.
        table: &'static str,
    },
    /// A `[bar.<name>]` and a `[surface.<name>]` share a name.
    #[error("[bar.{name}] and [surface.{name}] have the same name: keep one")]
    DuplicateName {
        /// The name.
        name: String,
    },
    /// The name of a surface is empty, too long, uses other characters or starts with `-` or `_`.
    #[error(
        "surface name \"{name}\" must be 1 to 32 characters of A-Z a-z 0-9 _ -, starting with a letter or digit"
    )]
    InvalidSurfaceName {
        /// The name as written.
        name: String,
    },
    /// `monitors` is an empty list, which no output could match.
    #[error("{}: monitors must not be empty; leave it unset to match every monitor", table_of(.bar))]
    EmptyMonitors {
        /// The bar.
        bar: String,
    },
    /// `escape` in `dismiss` while `keyboard = "none"`, so the bar never gets the key.
    #[error("{}: \"escape\" in dismiss needs keyboard = \"on_demand\" or \"exclusive\"", table_of(.bar))]
    EscapeNeedsKeyboard {
        /// The bar.
        bar: String,
    },
    /// `keyboard = "exclusive"` without `escape`: the bar would take every key with no way out.
    #[error("{}: keyboard = \"exclusive\" needs \"escape\" in dismiss", table_of(.bar))]
    ExclusiveNeedsEscape {
        /// The bar.
        bar: String,
    },
    /// A rule states neither `monitors` nor `focused`, so it would apply everywhere.
    #[error("{}: rule {index} states no condition; set monitors or focused", table_of(.bar))]
    RuleWithoutCondition {
        /// The bar.
        bar: String,
        /// The rule's place in the file, from 1.
        index: usize,
    },
    /// A rule sets a key that is not per monitor.
    #[error("{}: rule {index} cannot set {key}: {reason}", table_of(.bar))]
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
    #[error("{}: rule {index} on its own is invalid: {reason}", table_of(.bar))]
    RuleInvalidAlone {
        /// The bar.
        bar: String,
        /// The rule's place in the file, from 1.
        index: usize,
        /// The rule it breaks.
        reason: String,
    },
    /// The rules together break a cross-key rule when applied over the bar.
    #[error("{}: the rules together are invalid: {reason}", table_of(.bar))]
    RuleInvalidMerged {
        /// The bar.
        bar: String,
        /// The rule it breaks.
        reason: String,
    },
    /// `behavior` is set under `[bar.<name>.popup]`, though it is an exclusivity rule across bars.
    #[error("{}: popup.behavior is global and cannot be set per bar", table_of(.bar))]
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
    #[error("{}: invalid popup table: {reason}", table_of(.bar))]
    InvalidPopup {
        /// The bar.
        bar: String,
        /// What is wrong with the table.
        reason: String,
    },
    /// The animation tables, laid over each other for this bar, are invalid.
    #[error("{}: invalid animation: {error}", table_of(.bar))]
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

/// How a message names the table an error is in: `bar "<name>"`, or the label a surface's
/// errors carry, `surface "<name>"`. A name holds no space, so the two cannot be confused.
fn table_of(label: &str) -> String {
    if label.contains(' ') {
        label.to_string()
    } else {
        format!("bar \"{label}\"")
    }
}

impl From<cranky_primitives::InvalidBarName> for BarConfigError {
    fn from(error: cranky_primitives::InvalidBarName) -> Self {
        Self::InvalidName {
            name: error.name().to_string(),
        }
    }
}
