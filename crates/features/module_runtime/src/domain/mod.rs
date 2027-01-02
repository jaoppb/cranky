//! Pure module-runtime logic: the identity of each module site, pointer handling, and the
//! per-monitor render pipeline.
pub mod change;
pub mod current_module;
pub mod cursor;
pub mod identity;
pub mod pointer_handler;
pub mod render_pipeline;
pub mod scroll;
pub mod scroll_positions;
pub mod slider_hold;
pub mod slider_input;
pub mod stats;

pub(crate) use change::Change;
pub use current_module::{CurrentModule, InModule, current_module};
pub(crate) use identity::ModuleIdentity;
pub(crate) use pointer_handler::{PointerAction, PointerHandler};
pub use render_pipeline::{
    LayoutContext, PopupRenderLayout, RenderOutcome, RenderPipeline, RenderServices, paint_floating,
};
pub use scroll_positions::ScrollPositions;
pub use stats::{
    ModuleStats, MonitorStats, PassEnd, PassTimings, ScriptErrorKind, Segment, SegmentStats,
    StatsKey, StatsTable,
};
