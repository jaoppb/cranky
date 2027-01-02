//! Scrolls a box under the pointer: moves what is already laid out, paints its surface again and
//! works out anew what the still pointer is over. No script runs and nothing is laid out.
use super::cursor::surface_tree;
use super::runner::EventLoop;
use crate::domain::change::Change;
use crate::domain::pointer_handler::PointerTarget;
use crate::domain::render_pipeline::context::root_growth;
use crate::domain::render_pipeline::phases::ScaledCanvasFactory;
use crate::domain::scroll_positions::BoxScroll;
use crate::ports::LayoutEventSender;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::core::SurfaceKind;
use cranky_primitives::MonitorId;
use cranky_primitives::render::{Measure, PlacedBuffer};
use cranky_render::layout_engine::domain::{DisplayCommandSender, RenderNode};
use cranky_render::vdom::domain::UiCommandSender;

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    /// Scrolls the box `wheel` names and, when it moved, paints its surface again; true when the
    /// pointer is now over something else, so that the module must be rendered again.
    pub(super) fn scroll_box(&mut self, wheel: &BoxScroll) -> bool {
        if !self.move_box(wheel).is_changed() {
            return false;
        }
        let (monitor_id, surface) = (wheel.monitor(), wheel.surface());
        match surface {
            SurfaceKind::Bar => self.repaint_bar(monitor_id),
            SurfaceKind::Popup | SurfaceKind::Panel => self.repaint_floating(monitor_id, surface),
        }
        self.hover_again((monitor_id, surface))
    }

    /// Moves the content of the box `wheel` names in the tree of its surface.
    fn move_box(&mut self, wheel: &BoxScroll) -> Change {
        let monitor_id = wheel.monitor();
        let tree: Option<&mut RenderNode> = match wheel.surface() {
            SurfaceKind::Bar => self.render_pipeline.render_trees_mut().get_mut(monitor_id),
            SurfaceKind::Popup => self
                .popup_render_trees
                .get_mut(monitor_id)
                .map(|shown| &mut shown.1),
            SurfaceKind::Panel => self
                .panel_render_trees
                .get_mut(monitor_id)
                .map(|shown| &mut shown.1),
        };
        tree.map_or(Change::Unchanged, |tree| {
            self.pointer_handler.scrolls.scroll(tree, wheel)
        })
    }

    /// Paints the bar tree on `monitor_id` as it stands and sends it to its surface.
    fn repaint_bar(&mut self, monitor_id: &MonitorId) {
        let growth = root_growth(self.tree_role(), &self.bar_view_on(monitor_id));
        let scale = self.monitor_scale(monitor_id);
        let canvases = ScaledCanvasFactory::new(&mut self.services.canvas_factory, scale);
        let painted = self.render_pipeline.repaint((monitor_id, growth), canvases);
        if let Some((buffer, position, overhang)) = painted {
            let placed = PlacedBuffer::new(position, buffer);
            self.submit_buffer(monitor_id, (placed, overhang, Measure::Kept));
        }
    }

    /// Works out what is under the pointer's last position on `spot`, whose content has moved
    /// beneath it; true when that differs from what was hovered. No `on_hover` runs.
    fn hover_again(&mut self, spot: (&MonitorId, SurfaceKind)) -> bool {
        let last = self
            .pointer_handler
            .last_positions
            .get(&(spot.0.clone(), spot.1));
        let Some(pos) = last.copied() else {
            return false;
        };
        let trees = (
            &self.render_pipeline,
            &self.popup_render_trees,
            &self.panel_render_trees,
        );
        let Some(tree) = surface_tree(trees, spot) else {
            return false;
        };
        let target = PointerTarget::new(spot.0, tree);
        self.pointer_handler.handle_pointer_motion(target, pos).1
    }
}
