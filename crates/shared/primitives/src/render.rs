//! The painted pixel buffer a render pipeline hands to the surface manager, and the frame that
//! places it on a module's surface.
use crate::binary::BinaryData;
use crate::geometry::{Position, Size};
use crate::{BarName, ModuleId, MonitorId};

/// Pixels painted for one module on one monitor, sized in physical pixels, ready to copy into a shm
/// buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderBuffer {
    data: BinaryData,
    size: Size,
}

impl RenderBuffer {
    /// Pairs painted bytes with their size; the byte length is not checked against it.
    #[must_use]
    pub fn new(data: impl Into<BinaryData>, size: Size) -> Self {
        Self {
            data: data.into(),
            size,
        }
    }

    /// The size of the painted area.
    #[must_use]
    pub const fn size(&self) -> &Size {
        &self.size
    }

    /// The painted bytes.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        self.data.as_slice()
    }

    /// The width of the painted area in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.size.width()
    }

    /// The height of the painted area in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.size.height()
    }
}

/// A painted buffer and where its top-left corner goes on the surface it is shown on, in logical
/// pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedBuffer {
    position: Position,
    buffer: RenderBuffer,
}

impl PlacedBuffer {
    /// Places `buffer` with its top-left corner at `position`.
    #[must_use]
    pub const fn new(position: Position, buffer: RenderBuffer) -> Self {
        Self { position, buffer }
    }
}

/// Whether the render behind a frame changed the size its module measures.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// The module measures what it did before the render.
    #[default]
    Kept,
    /// The module measures another size, which it reports after sending the frame, so the
    /// surface the frame is shown on may be about to change size.
    Changed,
}

/// One frame a module painted for one monitor, with where it goes: the surface manager keeps the
/// latest one per module and monitor, and a popup composites one per embedded child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleFrame {
    bar: BarName,
    module_id: ModuleId,
    monitor_id: MonitorId,
    placed: PlacedBuffer,
    overhang: u32,
    measure: Measure,
}

impl ModuleFrame {
    /// The frame `module_id` painted for `monitor_id`, for the bar `main` until
    /// [`with_bar`](Self::with_bar) names another.
    #[must_use]
    pub fn new(module_id: ModuleId, monitor_id: MonitorId, placed: PlacedBuffer) -> Self {
        Self {
            bar: BarName::main(),
            module_id,
            monitor_id,
            placed,
            overhang: 0,
            measure: Measure::Kept,
        }
    }

    /// The buffer of a bar's root reaches `overhang` logical pixels past the bar across its
    /// edge, which the bar's surface takes without reserving it.
    #[must_use]
    pub const fn with_overhang(mut self, overhang: u32) -> Self {
        self.overhang = overhang;
        self
    }

    /// How far the buffer reaches past the bar, in logical pixels.
    #[must_use]
    pub const fn overhang(&self) -> u32 {
        self.overhang
    }

    /// Marks whether the render that painted the frame changed its module's measure.
    #[must_use]
    pub const fn with_measure(mut self, measure: Measure) -> Self {
        self.measure = measure;
        self
    }

    /// Whether the module's measure changed in the render that painted the frame.
    #[must_use]
    pub const fn measure(&self) -> Measure {
        self.measure
    }

    /// Names the bar the module belongs to, whose surface on the monitor the frame is shown on.
    #[must_use]
    pub fn with_bar(mut self, bar: BarName) -> Self {
        self.bar = bar;
        self
    }

    /// The bar of the module that painted this frame.
    #[must_use]
    pub const fn bar(&self) -> &BarName {
        &self.bar
    }

    /// The module that painted this frame: its frames replace each other under this id.
    #[must_use]
    pub const fn module_id(&self) -> ModuleId {
        self.module_id
    }

    /// The monitor this frame was painted for, whose bar it is shown on.
    #[must_use]
    pub const fn monitor_id(&self) -> &MonitorId {
        &self.monitor_id
    }

    /// Where the frame's top-left corner goes, in logical pixels of its parent surface.
    #[must_use]
    pub const fn position(&self) -> Position {
        self.placed.position
    }

    /// The pixels the module painted, at their physical (scaled) size.
    #[must_use]
    pub const fn buffer(&self) -> &RenderBuffer {
        &self.placed.buffer
    }
}
