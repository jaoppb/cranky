//! Which stage a module is in right now: what a frozen bar reports instead of silence.
use super::entry::ModuleStats;
use std::sync::Arc;
use std::time::Instant;

/// A stretch of work that runs on the runtime thread and can hang there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The script's `init`, while the module loads.
    Init,
    /// The script's `refresh`.
    Refresh,
    /// A callback the script bound to a click, a scroll, a slider move or a dismissal.
    Callback,
    /// The script's `render`.
    Script,
    /// The comparison of the new tree with the last one.
    Diff,
    /// The styling and layout of the tree.
    Layout,
    /// The painting of the laid-out tree.
    Paint,
}

impl Stage {
    /// The name readers print: `init`, `refresh`, `callback`, `script`, `diff`, `layout` or
    /// `paint`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Refresh => "refresh",
            Self::Callback => "callback",
            Self::Script => "script",
            Self::Diff => "diff",
            Self::Layout => "layout",
            Self::Paint => "paint",
        }
    }
}

/// A stage and when it began.
pub(super) type Marker = (Stage, Instant);

/// Marks a module as in a stage until it is dropped, when the mark goes back to what it was, so
/// an early return or a panic clears it too.
#[derive(Debug)]
#[must_use = "the stage ends when the guard is dropped"]
pub struct StageGuard {
    stats: Arc<ModuleStats>,
    previous: Option<Marker>,
}

impl StageGuard {
    pub(super) const fn new(stats: Arc<ModuleStats>, previous: Option<Marker>) -> Self {
        Self { stats, previous }
    }
}

impl Drop for StageGuard {
    fn drop(&mut self) {
        self.stats.set_marker(self.previous.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_guard_marks_the_stage_and_clears_it_on_drop() {
        let stats = Arc::new(ModuleStats::new());
        assert!(stats.in_stage().is_none());
        {
            let _guard = stats.enter(Stage::Layout);
            assert_eq!(
                stats.in_stage().map(|(stage, _)| stage),
                Some(Stage::Layout)
            );
        }
        assert!(stats.in_stage().is_none());
    }

    #[test]
    fn test_a_nested_stage_gives_back_the_outer_one() {
        let stats = Arc::new(ModuleStats::new());
        let _outer = stats.enter(Stage::Refresh);
        let outer_start = stats.in_stage().map(|(_, since)| since);
        drop(stats.enter(Stage::Callback));
        let back = stats.in_stage();
        assert_eq!(back.map(|(stage, _)| stage), Some(Stage::Refresh));
        assert_eq!(back.map(|(_, since)| since), outer_start);
    }

    #[test]
    fn test_every_stage_has_its_own_name() {
        let names = [
            Stage::Init,
            Stage::Refresh,
            Stage::Callback,
            Stage::Script,
            Stage::Diff,
            Stage::Layout,
            Stage::Paint,
        ]
        .map(Stage::name);
        assert_eq!(
            names,
            [
                "init", "refresh", "callback", "script", "diff", "layout", "paint"
            ]
        );
    }
}
