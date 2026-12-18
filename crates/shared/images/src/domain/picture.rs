//! A decoded picture and what the store answers about one.

use cranky_primitives::{BinaryData, Size};
use std::sync::Arc;

/// A decoded picture: straight RGBA rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    data: BinaryData,
    size: Size,
}

impl Picture {
    /// A picture of `size` pixels whose rows are `data`.
    #[must_use]
    pub const fn new(data: BinaryData, size: Size) -> Self {
        Self { data, size }
    }

    /// The RGBA pixels.
    #[must_use]
    pub const fn data(&self) -> &BinaryData {
        &self.data
    }

    /// The size in pixels.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }
}

/// What the store has for a source when a render asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// The picture is decoded.
    Ready(Arc<Picture>),
    /// The picture is loading.
    Pending,
    /// The last load failed.
    Failed,
}

/// The same as [`Lookup`] without the pixels, to compare two moments cheaply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The store does not know the source, or its failure is old enough to be tried again.
    Absent,
    /// The picture is loading.
    Pending,
    /// The picture is decoded.
    Ready,
    /// The last load failed.
    Failed,
}
