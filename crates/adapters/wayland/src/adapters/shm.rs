//! Double-buffered `wl_shm` pixel buffers that bar, module and popup surfaces attach.
//!
//! A two-slot buffer lets one slot be drawn while the compositor still reads the other; each slot
//! is a `wl_buffer` that carries the busy flag its release event clears.
use cranky_primitives::geometry::Size;
use cranky_unsafe::SharedMapping;
use std::io::Result;
use std::os::fd::AsFd;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;

/// Where shared-memory buffers come from: the compositor's `wl_shm` global and the directory
/// their backing files are created in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShmSource<'a> {
    shm: &'a WlShm,
    runtime_dir: &'a Path,
}

impl<'a> ShmSource<'a> {
    /// Allocates from the bound `shm` global, creating the backing files in `runtime_dir` (the
    /// session's `XDG_RUNTIME_DIR` in the app).
    pub(crate) const fn new(shm: &'a WlShm, runtime_dir: &'a Path) -> Self {
        Self { shm, runtime_dir }
    }
}

/// What the front slot of a buffer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Front {
    /// The frame attached last, or a buffer not yet marked as holding none.
    Frame,
    /// Nothing: the buffer replaced one and has not been drawn into.
    Blank,
}

pub(crate) struct ShmBuffer {
    front: Front,
    shm: SharedMapping,
    pool: WlShmPool,
    width: u32,
    height: u32,
    slots: [BufferSlot; 2],
    back_index: usize,
}

impl ShmBuffer {
    /// Allocates two `size` slots from `source`.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if creating or mapping the SHM file fails.
    pub(crate) fn new<S>(
        source: ShmSource<'_>,
        size: Size,
        queue_handle: &QueueHandle<S>,
    ) -> Result<Self>
    where
        S: wayland_client::Dispatch<wayland_client::protocol::wl_shm_pool::WlShmPool, ()>
            + wayland_client::Dispatch<wayland_client::protocol::wl_buffer::WlBuffer, BufferUserData>
            + 'static,
    {
        let (width, height) = (size.width(), size.height());
        let frame_size = frame_bytes(width, height);
        let total_size = frame_size.saturating_mul(2);
        let (shm, file) = SharedMapping::create(total_size, source.runtime_dir)?;

        let pool = source.shm.create_pool(
            file.as_fd(),
            i32::try_from(total_size).unwrap_or(i32::MAX),
            queue_handle,
            (),
        );

        let first = SlotGeometry::of_frame(width, height);
        let second = first.at_offset(i32::try_from(frame_size).unwrap_or_default());
        let slots = [
            create_slot(&pool, first, queue_handle),
            create_slot(&pool, second, queue_handle),
        ];

        Ok(Self {
            shm,
            pool,
            width,
            height,
            slots,
            back_index: 0,
            front: Front::Frame,
        })
    }

    #[must_use]
    pub(crate) fn mmap_mut(&mut self) -> &mut [u8] {
        let frame_size = frame_bytes(self.width, self.height);
        let offset = self.back_index.saturating_mul(frame_size);
        if self
            .slots
            .get(self.back_index)
            .is_some_and(BufferSlot::is_busy)
        {
            log_busy_back_slot(self.back_index);
        }
        let end = offset.saturating_add(frame_size);
        self.shm
            .bytes_mut()
            .get_mut(offset..end)
            .unwrap_or_default()
    }

    #[must_use]
    pub(crate) fn current_buffer(&self) -> &wayland_client::protocol::wl_buffer::WlBuffer {
        self.slots
            .get(self.back_index)
            .map_or_else(|| self.slots[0].buffer(), BufferSlot::buffer)
    }

    #[must_use]
    pub(crate) const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub(crate) const fn height(&self) -> u32 {
        self.height
    }

    /// The buffer holding the frame attached last, which stays intact until the next frame is
    /// drawn into the other slot and handed over.
    #[must_use]
    pub(crate) fn front_buffer(&self) -> &wayland_client::protocol::wl_buffer::WlBuffer {
        let front = 1usize.saturating_sub(self.back_index);
        self.slots
            .get(front)
            .map_or_else(|| self.slots[0].buffer(), BufferSlot::buffer)
    }

    /// Holds the front buffer until the compositor releases it: it was attached again.
    pub(crate) fn mark_front_busy(&self) {
        if let Some(slot) = self.slots.get(1usize.saturating_sub(self.back_index)) {
            slot.mark_busy();
        }
    }

    pub(crate) fn swap_buffers(&mut self) {
        if let Some(slot) = self.slots.get(self.back_index) {
            slot.mark_busy();
        }
        self.back_index = 1usize.saturating_sub(self.back_index);
        self.front = Front::Frame;
    }

    /// Records that nothing has been drawn into this buffer, which replaced another.
    pub(crate) const fn blank(&mut self) {
        self.front = Front::Blank;
    }

    /// What the front slot holds.
    pub(crate) const fn front(&self) -> Front {
        self.front
    }
}

impl Drop for ShmBuffer {
    fn drop(&mut self) {
        for slot in &self.slots {
            slot.buffer().destroy();
        }
        self.pool.destroy();
    }
}

/// The bytes one ARGB8888 frame of `width`×`height` takes.
fn frame_bytes(width: u32, height: u32) -> usize {
    usize::try_from(width.saturating_mul(height).saturating_mul(4)).unwrap_or_default()
}

/// Notes that `mmap_mut` hands out a back slot the compositor has not
/// released yet, which is drawn into anyway.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_busy_back_slot(slot: usize) {
    tracing::debug!(
        slot,
        "Target back buffer is still marked busy by compositor; writing anyway"
    );
}

/// Where one slot's ARGB8888 frame sits in the pool, as `create_buffer` takes it.
#[derive(Clone, Copy)]
struct SlotGeometry {
    offset: i32,
    width: i32,
    height: i32,
    stride: i32,
}

impl SlotGeometry {
    /// A `width`×`height` frame at the start of the pool.
    fn of_frame(width: u32, height: u32) -> Self {
        Self {
            offset: 0,
            width: i32::try_from(width).unwrap_or_default(),
            height: i32::try_from(height).unwrap_or_default(),
            stride: i32::try_from(width.saturating_mul(4)).unwrap_or_default(),
        }
    }

    /// The same frame `offset` bytes into the pool.
    const fn at_offset(self, offset: i32) -> Self {
        Self { offset, ..self }
    }
}

/// A slot whose `wl_buffer` is `geometry` of `pool`, not busy.
fn create_slot<S>(
    pool: &WlShmPool,
    geometry: SlotGeometry,
    queue_handle: &QueueHandle<S>,
) -> BufferSlot
where
    S: wayland_client::Dispatch<wayland_client::protocol::wl_buffer::WlBuffer, BufferUserData>
        + 'static,
{
    let busy = Arc::new(AtomicBool::new(false));
    let buffer = pool.create_buffer(
        geometry.offset,
        geometry.width,
        geometry.height,
        geometry.stride,
        wayland_client::protocol::wl_shm::Format::Argb8888,
        queue_handle,
        BufferUserData::new(busy.clone()),
    );
    BufferSlot::new(buffer, busy)
}

#[derive(Clone, Debug)]
pub(crate) struct BufferUserData {
    busy: Arc<AtomicBool>,
}

impl BufferUserData {
    #[must_use]
    pub(crate) const fn new(busy: Arc<AtomicBool>) -> Self {
        Self { busy }
    }

    /// Frees the buffer for drawing again: the compositor released it.
    pub(crate) fn mark_released(&self) {
        self.busy.store(false, Ordering::Release);
    }
}

pub(in crate::adapters) struct BufferSlot {
    buffer: wayland_client::protocol::wl_buffer::WlBuffer,
    busy: Arc<AtomicBool>,
}

impl BufferSlot {
    #[must_use]
    pub(crate) const fn new(
        buffer: wayland_client::protocol::wl_buffer::WlBuffer,
        busy: Arc<AtomicBool>,
    ) -> Self {
        Self { buffer, busy }
    }

    #[must_use]
    pub(crate) const fn buffer(&self) -> &wayland_client::protocol::wl_buffer::WlBuffer {
        &self.buffer
    }

    #[must_use]
    pub(crate) fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    /// Holds the buffer until the compositor releases it: it was just handed over for display.
    pub(crate) fn mark_busy(&self) {
        self.busy.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::{BufferSlot, BufferUserData};
    use cranky_unsafe::SharedMapping;
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn test_buffer_user_data_and_busy_state() {
        let busy = Arc::new(AtomicBool::new(false));
        let user_data = BufferUserData::new(busy.clone());
        let slot = slot_sharing(busy.clone());

        assert!(!user_data.is_busy());
        assert!(!busy.load(Ordering::SeqCst));

        slot.mark_busy();
        assert!(user_data.is_busy());
        assert!(busy.load(Ordering::SeqCst));

        let cloned_data = user_data.clone();
        assert!(cloned_data.is_busy());

        user_data.mark_released();
        assert!(!user_data.is_busy());
        assert!(!cloned_data.is_busy());
    }

    /// A slot over an inert `wl_buffer`, sharing the busy flag `busy`.
    fn slot_sharing(busy: Arc<AtomicBool>) -> BufferSlot {
        let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
        let backend = wayland_client::backend::Backend::connect(client).unwrap();
        let buffer =
            <wayland_client::protocol::wl_buffer::WlBuffer as wayland_client::Proxy>::inert(
                backend.downgrade(),
            );
        BufferSlot::new(buffer, busy)
    }

    /// The slot marks its buffer busy on hand-over; the release event, through the user data sharing
    /// the flag, frees it again.
    #[test]
    fn test_slot_busy_until_release() {
        let busy = Arc::new(AtomicBool::new(false));
        let slot = slot_sharing(busy.clone());
        let user_data = BufferUserData::new(busy);
        assert!(!slot.is_busy());
        slot.mark_busy();
        assert!(slot.is_busy());
        assert!(user_data.is_busy());
        user_data.mark_released();
        assert!(!slot.is_busy());
    }

    #[test]
    fn test_double_buffering_memory_slicing_simulation() {
        let tmp = Path::new("/tmp");
        let width = 10u32;
        let height = 10u32;
        let frame_size = usize::try_from(width.saturating_mul(height).saturating_mul(4)).unwrap();
        let total_size = frame_size.saturating_mul(2);

        let (mut shm, _file) = SharedMapping::create(total_size, tmp).unwrap();
        assert_eq!(shm.bytes_mut().len(), total_size);

        // Slot 0 write
        let back_index_0 = 0;
        let offset_0 = back_index_0 * frame_size;
        let slot_0 = &mut shm.bytes_mut()[offset_0..offset_0 + frame_size];
        slot_0.fill(0xAA);

        // Slot 1 write
        let back_index_1 = 1;
        let offset_1 = back_index_1 * frame_size;
        let slot_1 = &mut shm.bytes_mut()[offset_1..offset_1 + frame_size];
        slot_1.fill(0xBB);

        // Verify slot 0 and slot 1 do not overlap or overwrite each other
        let full = shm.bytes_mut();
        assert!(full[..frame_size].iter().all(|&byte| byte == 0xAA));
        assert!(
            full[frame_size..total_size]
                .iter()
                .all(|&byte| byte == 0xBB)
        );
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl BufferUserData {
        #[must_use]
        pub(crate) fn is_busy(&self) -> bool {
            self.busy.load(Ordering::Acquire)
        }
    }
}
