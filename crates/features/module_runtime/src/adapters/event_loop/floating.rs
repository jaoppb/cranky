//! Shows, updates and hides the popup, panel and tooltip of one module on one monitor.
use crate::domain::render_pipeline::FloatingHold;
use crate::domain::{ModuleStats, PopupRenderLayout, RenderOutcome, paint_floating};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::core::SurfaceKind;
use cranky_primitives::geometry::{Rect, Scale};
use cranky_primitives::{BarName, ModuleId, MonitorId, PopupOffset};
use cranky_render::layout_engine::domain::{
    DisplayCommand, DisplayCommandSender, FloatingKind, PopupTarget, RenderNode, ShowFloating,
};
use std::collections::HashMap;

/// One module's cache of what it last showed for one floating kind, per monitor.
type FloatingTrees = HashMap<MonitorId, (Option<Rect>, RenderNode)>;

/// What one render asks of one floating kind.
struct FloatingRequest<'a> {
    kind: FloatingKind,
    node: Option<&'a RenderNode>,
    anchor_rect: Option<Rect>,
    offset: Option<PopupOffset>,
    /// Whether an embedded child has not settled on its host width yet.
    hold: FloatingHold,
}

/// Everything the three floating kinds of one module share on one monitor for
/// one render.
pub(super) struct FloatingDispatcher<'a, DS: DisplayCommandSender, F: CanvasFactory> {
    pub(super) display_sender: &'a DS,
    /// The bar the module belongs to, which its popups and panels open from.
    pub(super) bar: &'a BarName,
    /// The module whose popup and panel these are, which names their surfaces.
    pub(super) module_id: ModuleId,
    pub(super) canvas_factory: &'a mut F,
    /// Where the time of painting floating content is written: it is painted here, after the
    /// pass that laid it out wrote its own numbers.
    pub(super) stats: &'a ModuleStats,
    pub(super) scale: Scale,
    pub(super) monitor_id: &'a MonitorId,
    /// The floating surface this module is itself embedded in, if any: a
    /// popup, panel or tooltip opened from inside it nests under that one.
    pub(super) parent: Option<FloatingKind>,
}

impl<DS: DisplayCommandSender, F: CanvasFactory> FloatingDispatcher<'_, DS, F> {
    /// The popup or panel this module owns on this monitor.
    fn target(&self) -> PopupTarget {
        PopupTarget::new(self.module_id, self.monitor_id.clone()).with_bar(self.bar.clone())
    }

    /// Shows, updates or hides one floating kind for one monitor.
    ///
    /// `trees` is this module's own cache of what it last showed for `kind` on
    /// this monitor — the same cache the module's hit-testing reads, so there is
    /// exactly one place that remembers "what's currently there," not a
    /// hit-testing copy and a separate dedup copy. The cached pair is the
    /// content *and* the anchor it was positioned against: content identical to
    /// what's cached is never repainted or resent, but a dispatch still goes out
    /// whenever the anchor moved even if the content didn't, since that's what
    /// actually repositions the floating surface on screen (a sibling module's
    /// width changing this module's x-offset on the same render tick, while the
    /// popup's own content stays the same). Comparing the node alone would miss
    /// that and leave the popup visually stuck at its old position.
    fn dispatch(&mut self, trees: &mut FloatingTrees, request: FloatingRequest<'_>) {
        // An embedded child has not settled on its host width yet: leave the
        // surface exactly as it is (closed, or showing its previous frame)
        // rather than present a frame at the wrong width.
        if request.hold == FloatingHold::Held {
            return;
        }
        let Some(node) = request.node else {
            self.hide(trees, request.kind);
            return;
        };

        let anchor_rect = request.anchor_rect;
        let unchanged = trees
            .get(self.monitor_id)
            .is_some_and(|(cached_anchor, cached_node)| {
                *cached_anchor == anchor_rect && cached_node == node
            });
        trees.insert(self.monitor_id.clone(), (anchor_rect, node.clone()));
        if unchanged {
            return;
        }
        self.show(node, request);
    }

    /// Forgets what this monitor showed for `kind`, and hides its surface if anything was shown.
    fn hide(&self, trees: &mut FloatingTrees, kind: FloatingKind) {
        if trees.remove(self.monitor_id).is_some() {
            self.display_sender
                .send_display_command(DisplayCommand::HideFloatingSurface { kind });
        }
    }

    /// Paints `node`, the request's content, at this monitor's scale and shows it at the
    /// request's anchor and offset, nested under `self.parent`; nothing when it cannot be painted.
    fn show(&mut self, node: &RenderNode, request: FloatingRequest<'_>) {
        let logical_size = *node.rect().size();
        let Some((buffer, took)) = paint_floating(node, self.canvas_factory, self.scale) else {
            return;
        };
        self.stats.record_floating_paint(self.monitor_id, took);
        self.display_sender
            .send_display_command(DisplayCommand::ShowFloatingSurface(
                ShowFloating::new(request.kind, buffer, logical_size)
                    .with_monitor_id(Some(self.monitor_id.clone()))
                    .with_anchor_rect(request.anchor_rect)
                    .with_offset(request.offset)
                    .with_parent(self.parent.clone()),
            ));
    }

    /// Shows `shown`, what the popup or panel already displays, as its tree stands now.
    pub(super) fn show_again(
        &mut self,
        (anchor_rect, node): &(Option<Rect>, RenderNode),
        (surface, offset): (SurfaceKind, Option<PopupOffset>),
    ) {
        let kind = match surface {
            SurfaceKind::Popup => FloatingKind::Popup(self.target()),
            SurfaceKind::Panel => FloatingKind::Panel(self.target()),
            SurfaceKind::Bar => return,
        };
        let request = FloatingRequest {
            kind,
            node: Some(node),
            anchor_rect: *anchor_rect,
            offset,
            hold: FloatingHold::Present,
        };
        self.show(node, request);
    }

    pub(super) fn popups(&mut self, trees: &mut FloatingTrees, outcome: &RenderOutcome) {
        let popup_layout = outcome.popup_layout();
        let request = FloatingRequest {
            kind: FloatingKind::Popup(self.target()),
            node: popup_layout.map(PopupRenderLayout::node),
            anchor_rect: popup_layout.map(PopupRenderLayout::anchor_rect),
            offset: popup_layout.and_then(PopupRenderLayout::offset),
            hold: outcome.popup_hold(),
        };
        self.dispatch(trees, request);
    }

    pub(super) fn panels(&mut self, trees: &mut FloatingTrees, outcome: &RenderOutcome) {
        let request = FloatingRequest {
            kind: FloatingKind::Panel(self.target()),
            node: outcome.panel_layout(),
            anchor_rect: None,
            offset: None,
            hold: outcome.panel_hold(),
        };
        self.dispatch(trees, request);
    }

    /// A tooltip triggered on an element inside a module embedded in an open
    /// popup/panel (`ui.module()` nested inside floating content) nests the
    /// same way that module's own popup/panel would: under `self.parent`, not
    /// always under nothing.
    pub(super) fn tooltips(&mut self, trees: &mut FloatingTrees, outcome: &RenderOutcome) {
        let request = FloatingRequest {
            kind: FloatingKind::Tooltip,
            node: outcome.tooltip_layout(),
            anchor_rect: None,
            offset: None,
            hold: outcome.tooltip_hold(),
        };
        self.dispatch(trees, request);
    }
}
