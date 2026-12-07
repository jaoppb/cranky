//! Senders and surface managers that swallow or record what a module sends.

use crate::ports::{LayoutEvent, LayoutEventSender};
use cranky_primitives::render::ModuleFrame;
use cranky_render::layout_engine::domain::{DisplayCommand, DisplayCommandSender};
use cranky_render::vdom::domain::{UiCommand, UiCommandSender};

/// A layout event sender that drops every event.
#[derive(Debug)]
pub struct MockLayoutSender;
impl LayoutEventSender for MockLayoutSender {
    fn send_layout_event(&self, _event: LayoutEvent) {}
}

/// A layout event sender that forwards every event into a std channel.
#[derive(Debug)]
pub struct ChannelLayoutSender {
    tx: std::sync::mpsc::Sender<LayoutEvent>,
}
impl ChannelLayoutSender {
    /// A sender that forwards into `tx`.
    #[must_use]
    pub const fn new(tx: std::sync::mpsc::Sender<LayoutEvent>) -> Self {
        Self { tx }
    }
}
impl LayoutEventSender for ChannelLayoutSender {
    fn send_layout_event(&self, event: LayoutEvent) {
        let _ = self.tx.send(event);
    }
}

/// A display command sender that drops every command.
#[derive(Debug)]
pub struct MockDisplaySender;
impl DisplayCommandSender for MockDisplaySender {
    fn send_display_command(&self, _cmd: DisplayCommand) {}
}

/// A display command sender that forwards every command into a std channel.
#[derive(Debug)]
pub struct ChannelDisplaySender {
    tx: std::sync::mpsc::Sender<DisplayCommand>,
}
impl ChannelDisplaySender {
    /// A sender that forwards into `tx`.
    #[must_use]
    pub const fn new(tx: std::sync::mpsc::Sender<DisplayCommand>) -> Self {
        Self { tx }
    }
}
impl DisplayCommandSender for ChannelDisplaySender {
    fn send_display_command(&self, cmd: DisplayCommand) {
        let _ = self.tx.send(cmd);
    }
}

/// A UI command sender that drops every command.
#[derive(Debug)]
pub struct MockUiSender;
impl UiCommandSender for MockUiSender {
    fn send_ui_command(&self, _cmd: UiCommand) {}
}

/// A UI command sender that forwards every command into a std channel.
#[derive(Debug)]
pub struct ChannelUiSender {
    tx: std::sync::mpsc::Sender<UiCommand>,
}

impl ChannelUiSender {
    /// A sender that forwards into `tx`.
    #[must_use]
    pub const fn new(tx: std::sync::mpsc::Sender<UiCommand>) -> Self {
        Self { tx }
    }
}
impl UiCommandSender for ChannelUiSender {
    fn send_ui_command(&self, cmd: UiCommand) {
        let _ = self.tx.send(cmd);
    }
}

/// A surface manager that discards every frame.
#[derive(Debug)]
pub struct MockSurfaceManager;

impl crate::ports::SurfaceManagerPort for MockSurfaceManager {
    fn submit_buffer(&self, _frame: ModuleFrame) {}
}

/// Keeps every frame submitted to it, with the parent surface it was submitted under.
#[derive(Debug, Default)]
pub struct RecordingSurfaceManager {
    frames: std::sync::Mutex<Vec<(ModuleFrame, Option<crate::ports::SurfaceParent>)>>,
}

impl RecordingSurfaceManager {
    /// Hands over the frames received so far, each with its parent surface, and forgets them.
    #[must_use]
    pub fn take_frames(&self) -> Vec<(ModuleFrame, Option<crate::ports::SurfaceParent>)> {
        std::mem::take(&mut *self.guard())
    }

    /// How many frames were received and not yet taken.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.guard().len()
    }

    /// Forgets the frames received so far.
    pub fn clear_frames(&self) {
        self.guard().clear();
    }

    fn record(&self, frame: ModuleFrame, parent: Option<crate::ports::SurfaceParent>) {
        self.guard().push((frame, parent));
    }

    fn guard(
        &self,
    ) -> std::sync::MutexGuard<'_, Vec<(ModuleFrame, Option<crate::ports::SurfaceParent>)>> {
        self.frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl crate::ports::SurfaceManagerPort for RecordingSurfaceManager {
    fn submit_buffer(&self, frame: ModuleFrame) {
        self.record(frame, None);
    }

    fn submit_child_buffer(&self, frame: ModuleFrame, parent: Option<crate::ports::SurfaceParent>) {
        self.record(frame, parent);
    }
}
