//! Commands that modules and the Wayland adapter send to the app loop to render, to show and
//! hide floating surfaces or to set the pointer cursor.
use super::popup::FloatingKind;
use cranky_events::core::SurfaceKind;
use cranky_primitives::cursor::CursorShape;
use cranky_primitives::geometry::{Rect, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{ModuleId, MonitorId};

/// Everything needed to show or update one floating surface.
///
/// Bundled so that adding `parent` (Phase 5 nesting) didn't push
/// `DisplayServerPort::show_floating_surface` past clippy's
/// `too_many_arguments` threshold. `logical_size` travels separately from
/// `buffer`'s own (physical, scaled) size because the positioner needs
/// logical units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShowFloating {
    kind: FloatingKind,
    monitor_id: Option<MonitorId>,
    anchor_rect: Option<Rect>,
    buffer: RenderBuffer,
    logical_size: Size,
    offset: Option<cranky_primitives::PopupOffset>,
    /// The floating surface this one nests inside (decision 7), if any —
    /// the `FloatingKind` whose surface contains the subsurface of the
    /// module that owns this popup/panel. `None` for one owned by a module
    /// embedded directly in the bar tree.
    parent: Option<FloatingKind>,
}

impl ShowFloating {
    /// A request to show the `kind` surface with `buffer` painted at `logical_size`, anchored
    /// nowhere in particular, with no offset and no parent surface.
    #[must_use]
    pub const fn new(kind: FloatingKind, buffer: RenderBuffer, logical_size: Size) -> Self {
        Self {
            kind,
            monitor_id: None,
            anchor_rect: None,
            buffer,
            logical_size,
            offset: None,
            parent: None,
        }
    }

    /// This request for the surface on `monitor_id`.
    #[must_use]
    pub fn with_monitor_id(mut self, monitor_id: Option<MonitorId>) -> Self {
        self.monitor_id = monitor_id;
        self
    }

    /// This request anchored to `anchor_rect`.
    #[must_use]
    pub const fn with_anchor_rect(mut self, anchor_rect: Option<Rect>) -> Self {
        self.anchor_rect = anchor_rect;
        self
    }

    /// This request shifted by `offset` from its anchor.
    #[must_use]
    pub const fn with_offset(mut self, offset: Option<cranky_primitives::PopupOffset>) -> Self {
        self.offset = offset;
        self
    }

    /// This request with the surface sized `logical_size` in logical pixels.
    #[must_use]
    pub const fn with_logical_size(mut self, logical_size: Size) -> Self {
        self.logical_size = logical_size;
        self
    }

    /// This request nested inside the `parent` floating surface.
    #[must_use]
    pub fn with_parent(mut self, parent: Option<FloatingKind>) -> Self {
        self.parent = parent;
        self
    }

    /// Which floating surface to show.
    #[must_use]
    pub const fn kind(&self) -> &FloatingKind {
        &self.kind
    }

    /// The monitor the surface belongs on, if the request names one.
    #[must_use]
    pub const fn monitor_id(&self) -> Option<&MonitorId> {
        self.monitor_id.as_ref()
    }

    /// The rect of the element the surface is anchored to, if any.
    #[must_use]
    pub const fn anchor_rect(&self) -> Option<Rect> {
        self.anchor_rect
    }

    /// The painted content, in physical pixels.
    #[must_use]
    pub const fn buffer(&self) -> &RenderBuffer {
        &self.buffer
    }

    /// The size the content takes in logical pixels.
    #[must_use]
    pub const fn logical_size(&self) -> Size {
        self.logical_size
    }

    /// How far the surface sits from its anchor, if the module asked for a shift.
    #[must_use]
    pub const fn offset(&self) -> Option<cranky_primitives::PopupOffset> {
        self.offset
    }

    /// Splits the request into the surface to show, the one it nests inside and its content.
    #[must_use]
    pub fn into_surface(self) -> (FloatingKind, Option<FloatingKind>, RenderBuffer) {
        (self.kind, self.parent, self.buffer)
    }

    /// The floating surface this one nests inside, if any.
    #[must_use]
    pub const fn parent(&self) -> Option<&FloatingKind> {
        self.parent.as_ref()
    }
}

/// The cursor a module wants while the pointer is over one of its surfaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorRequest {
    target: (ModuleId, MonitorId, SurfaceKind),
    shape: CursorShape,
}

impl CursorRequest {
    /// Asks for `shape` while the pointer is over `target`: a module's surface on a monitor.
    #[must_use]
    pub const fn new(target: (ModuleId, MonitorId, SurfaceKind), shape: CursorShape) -> Self {
        Self { target, shape }
    }

    /// The surface the pointer must be over for the request to apply.
    #[must_use]
    pub const fn target(&self) -> &(ModuleId, MonitorId, SurfaceKind) {
        &self.target
    }

    /// The cursor asked for.
    #[must_use]
    pub const fn shape(&self) -> CursorShape {
        self.shape
    }
}

/// Request from a module or the Wayland adapter to the app loop, which owns the display server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayCommand {
    /// Re-render every module; the Wayland adapter sends it after each non-zero bar configure
    /// (including resizes) and when an output is removed.
    RequestRender,
    /// The module has already laid out and painted this floating surface's
    /// content — Wayland's job is placing and blitting a buffer, never
    /// computing one.
    ShowFloatingSurface(ShowFloating),
    /// Unmap the floating surface identified by `kind`.
    HideFloatingSurface {
        /// Which floating surface to hide.
        kind: FloatingKind,
    },
    /// Set the pointer cursor, if the pointer is still where the request says.
    SetCursor(CursorRequest),
}

/// Where a module sends the requests the app loop answers by driving the display server.
pub trait DisplayCommandSender: Send + Sync {
    /// Sends `cmd` to the app loop.
    fn send_display_command(&self, cmd: DisplayCommand);
}

impl<F> DisplayCommandSender for F
where
    F: Fn(DisplayCommand) + Send + Sync,
{
    fn send_display_command(&self, cmd: DisplayCommand) {
        self(cmd);
    }
}

impl DisplayCommandSender for tokio::sync::mpsc::Sender<DisplayCommand> {
    fn send_display_command(&self, cmd: DisplayCommand) {
        if let Err(error) = self.try_send(cmd) {
            log_tokio_send_failed(&error);
        }
    }
}

impl DisplayCommandSender for std::sync::mpsc::Sender<DisplayCommand> {
    fn send_display_command(&self, cmd: DisplayCommand) {
        if let Err(error) = self.send(cmd) {
            log_std_send_failed(&error);
        }
    }
}

/// Logs that the tokio channel refused a display command.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_tokio_send_failed(error: &tokio::sync::mpsc::error::TrySendError<DisplayCommand>) {
    tracing::error!(?error, "failed to send display command via tokio channel");
}

/// Logs that the std channel refused a display command.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_std_send_failed(error: &std::sync::mpsc::SendError<DisplayCommand>) {
    tracing::error!(?error, "failed to send display command via std channel");
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::capture_logs;

    const TARGET: &str = "cranky_render::layout_engine::domain::commands";

    fn hide_tooltip() -> DisplayCommand {
        DisplayCommand::HideFloatingSurface {
            kind: FloatingKind::Tooltip,
        }
    }

    /// A closure is handed every command.
    #[test]
    fn a_closure_receives_the_command() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let forward = move |cmd| sender.send(cmd).unwrap();
        forward.send_display_command(hide_tooltip());
        assert_eq!(receiver.try_recv(), Ok(hide_tooltip()));
    }

    /// A tokio channel delivers the command; one that is full drops it and logs why.
    #[test]
    fn a_tokio_channel_delivers_and_logs_a_full_channel() {
        let (sender, mut receiver) = tokio::sync::mpsc::channel(1);
        let logs = capture_logs(|| {
            sender.send_display_command(hide_tooltip());
            sender.send_display_command(hide_tooltip());
        });
        assert_eq!(receiver.try_recv(), Ok(hide_tooltip()));
        assert!(receiver.try_recv().is_err());
        assert!(logs.contains(&format!(
            "ERROR {TARGET}: failed to send display command via tokio channel error=\"Full(..)\""
        )));
    }

    /// A std channel delivers the command; one whose receiver is gone drops it and logs why.
    #[test]
    fn a_std_channel_delivers_and_logs_a_closed_channel() {
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send_display_command(hide_tooltip());
        assert_eq!(receiver.try_recv(), Ok(hide_tooltip()));
        drop(receiver);
        let logs = capture_logs(|| sender.send_display_command(hide_tooltip()));
        assert!(logs.contains(&format!(
            "ERROR {TARGET}: failed to send display command via std channel error=SendError {{ .. }}"
        )));
    }
}
