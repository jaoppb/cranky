//! Asks the display for the cursor of what is under the pointer, when that changes.
use super::runner::EventLoop;
use crate::domain::RenderPipeline;
use crate::ports::LayoutEventSender;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::core::SurfaceKind;
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Rect;
use cranky_render::layout_engine::domain::{
    CursorRequest, DisplayCommand, DisplayCommandSender, RenderNode,
};
use cranky_render::vdom::domain::UiCommandSender;
use std::collections::HashMap;

/// The laid-out trees of a module: its own, per monitor, and those of its popup and panel.
pub(super) type SurfaceTrees<'a> = (
    &'a RenderPipeline,
    &'a HashMap<MonitorId, (Option<Rect>, RenderNode)>,
    &'a HashMap<MonitorId, (Option<Rect>, RenderNode)>,
);

/// The tree of `surface` on `monitor_id`, if it has one.
pub(super) fn surface_tree<'a>(
    (pipeline, popups, panels): SurfaceTrees<'a>,
    (monitor_id, surface): (&MonitorId, SurfaceKind),
) -> Option<&'a RenderNode> {
    match surface {
        SurfaceKind::Bar => pipeline.render_trees().get(monitor_id),
        SurfaceKind::Popup => popups.get(monitor_id).map(|(_, node)| node),
        SurfaceKind::Panel => panels.get(monitor_id).map(|(_, node)| node),
    }
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    /// Sends the cursor for what is under the pointer now, if the pointer is over this module and
    /// it differs from the last one sent.
    pub(super) fn refresh_cursor(&mut self) {
        let Some((monitor_id, surface)) = self.pointer_handler.cursor.over() else {
            return;
        };
        let trees = (
            &self.render_pipeline,
            &self.popup_render_trees,
            &self.panel_render_trees,
        );
        let Some(tree) = surface_tree(trees, (monitor_id, surface)) else {
            return;
        };
        let Some(shape) = self.pointer_handler.cursor_shape(tree) else {
            return;
        };
        let Some(monitor_id) = self.pointer_handler.cursor.changed_to(shape) else {
            return;
        };
        let request = CursorRequest::new((self.ctx.id(), monitor_id, surface), shape);
        self.ctx
            .display_sender()
            .send_display_command(DisplayCommand::SetCursor(request));
    }
}
