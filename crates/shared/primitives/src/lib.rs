//! Value types shared by every layer: geometry, ids, colors, monitors, layout results and render
//! buffers.
mod bar;
mod binary;
pub mod color;
pub mod cursor;
pub mod dynamic;
mod edge;
mod focus;
pub mod geometry;
mod ids;
pub mod layout;
mod monitor;
pub mod numeric;
mod options;
pub mod render;
#[cfg(test)]
mod tests;
mod text_align;
mod variant;

pub use bar::{BarName, InvalidBarName};
pub use binary::BinaryData;
pub use color::{Color, DrawingColor};
pub use dynamic::DynamicValue;
pub use edge::{Edge, Orientation};
pub use focus::MonitorFocus;
pub use geometry::PopupOffset;
pub use geometry::Scale;
pub use geometry::{Position, Size};
pub use ids::{FunctionName, ModuleId, ModuleInstanceId, ModuleName, MonitorId};
pub use layout::SizeConstraint;
pub use layout::{
    ChildBounds, ChildModuleLayout, ChildReport, ChildSizesMap, LayoutSurface, ModuleKey,
    ModuleSite,
};
pub use monitor::{ScriptMonitorInfo, ScriptWorkspaceId};
pub use options::ModuleOptions;
pub use text_align::{TextAlign, TextAlignment};
pub use variant::{BarVariant, ContentVariant};
