//! Dispatches what one render produced: the monitors the actor covers, the layout events and
//! child buffer sent to the parent, and the popup, panel and tooltip display commands.
use super::runner::EventLoop;
use crate::domain::render_pipeline::{FloatingHold, ScaledCanvasFactory, paint_timed};
use crate::domain::{ModuleStats, PopupRenderLayout, RenderOutcome};
use crate::ports::SurfaceParent;
use crate::ports::{LayoutEvent, LayoutEventSender};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::signals::SignalHub;
use cranky_primitives::geometry::{Rect, Scale};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{BarName, LayoutSurface, ModuleId, MonitorId, PopupOffset};
use cranky_render::layout_engine::domain::{
    DisplayCommand, DisplayCommandSender, FloatingKind, PopupTarget, RenderNode, ShowFloating,
};
use cranky_render::vdom::domain::UiCommandSender;
use std::collections::{HashMap, HashSet};

/// Whether a module actor is embedded in a parent's tree or stands on its own.
#[derive(Debug, Clone, Copy)]
pub(super) enum Embedding<'a> {
    /// The bar itself, or any module with no parent: it covers every monitor.
    TopLevel,
    /// A module some parent embeds, present on a monitor only while that parent gives it a site.
    Embedded {
        /// Every monitor the actor has rendered for: one of them with no layout lost its site.
        seen: &'a HashSet<MonitorId>,
    },
}

/// Only ever consults which monitors have *some* entry, never a value — kept
/// generic so it isn't coupled to whatever a layout channel's value type is.
///
/// A top-level actor (`Embedding::TopLevel` — the bar itself, or any module
/// with no parent) has no "site" to lose: it always covers every monitor
/// Wayland currently reports, on every pass. Suspension (decision 14) only
/// makes sense for an *embedded* actor, whose presence on a monitor is a
/// fact some parent asserts by giving it a rect in `layouts` — for that
/// actor, `seen` (every monitor this actor has ever produced a render tree
/// for, i.e. `RenderPipeline::render_trees` keys, carried by
/// `Embedding::Embedded`) matters: a monitor already in `seen` but absent
/// from `layouts` has no live site any more (its embedding rect was
/// withdrawn) and must stay suspended, not be rediscovered via the
/// bootstrap path below. A monitor this embedded actor
/// never rendered before still needs that bootstrap path: it renders once,
/// unconstrained, purely to report an intrinsic size before its parent has
/// assigned it a rect.
///
/// Wayland's `monitor_scales` is the sole authority on whether a monitor
/// exists at all: it's populated the moment an output's `wl_output::Name`/
/// `Scale` event arrives and cleaned the moment its global is removed,
/// whereas Hyprland's own view can lag a hotplug by a beat (workspaces move
/// onto a new monitor before `monitoraddedv2` arrives) and `module_sizes` is
/// a cache that only ever gains entries — unioning either of those in, as
/// this used to, let a disconnected monitor stay "discovered" forever. A
/// `layouts` entry for a monitor Wayland doesn't (or no longer) know about
/// is likewise never a discovery source on its own — layout is a
/// consequence of a Wayland surface existing, not the other way round.
#[must_use]
pub(super) fn discover_monitors<V>(
    hub: &SignalHub,
    layouts: &HashMap<MonitorId, V>,
    embedding: Embedding<'_>,
) -> Vec<MonitorId> {
    let wayland_monitors: HashSet<MonitorId> =
        hub.monitor_scales_rx().borrow().keys().cloned().collect();
    let Embedding::Embedded { seen } = embedding else {
        return wayland_monitors.into_iter().collect();
    };
    let mut all_monitors: HashSet<MonitorId> = HashSet::new();
    for monitor in layouts.keys() {
        if wayland_monitors.contains(monitor) {
            all_monitors.insert(monitor.clone());
        }
    }
    for monitor in &wayland_monitors {
        if !seen.contains(monitor) {
            all_monitors.insert(monitor.clone());
        }
    }
    all_monitors.into_iter().collect()
}

/// Builds this child's `SurfaceParent` from its fixed embedding `surface`
/// (decision 5: identity, and so embedding site, is fixed for the actor's
/// life) plus the monitor being rendered — a popup/panel's `FloatingKind`
/// needs both `parent_id` and `monitor_id` to name the exact floating
/// surface this child lives inside.
pub(super) fn surface_parent_for(owner: PopupTarget, surface: LayoutSurface) -> SurfaceParent {
    match surface {
        LayoutSurface::Bar => SurfaceParent::Bar,
        LayoutSurface::Popup => SurfaceParent::Floating(FloatingKind::Popup(owner)),
        LayoutSurface::Panel => SurfaceParent::Floating(FloatingKind::Panel(owner)),
        LayoutSurface::Tooltip => SurfaceParent::Floating(FloatingKind::Tooltip),
    }
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    pub(super) fn dispatch_outcome_layouts(
        &mut self,
        monitor_id: &MonitorId,
        outcome: &RenderOutcome,
    ) {
        let layout_sender = self.ctx.layout_sender();
        let module_id = self.ctx.id();
        let has_children_now = !outcome.child_layouts().is_empty();
        let had_children_before = self
            .child_layouts_present
            .get(monitor_id)
            .copied()
            .unwrap_or(false);

        // Sent whenever there's something to report, and once more — with an
        // empty list — the render where a parent's last child disappears (a
        // popup that just closed): `AppState` needs that transition to clear
        // the stale `computed_layouts` entry and suspend the child (decision
        // 14). A parent that never had children stays silent, exactly as
        // before.
        if has_children_now || had_children_before {
            layout_sender.send_layout_event(LayoutEvent::ContainerLayoutsCalculated {
                parent_id: module_id,
                monitor_id: monitor_id.clone(),
                layouts: outcome.child_layouts().to_vec(),
            });
        }
        self.child_layouts_present
            .insert(monitor_id.clone(), has_children_now);

        if let Some(size_change) = outcome.size_change() {
            layout_sender.send_layout_event(LayoutEvent::ModuleSizeChanged {
                monitor_id: monitor_id.clone(),
                module_id,
                size: size_change.new_size(),
                settled_width: size_change.settled_width(),
            });
        }
    }

    /// The popup or panel `parent_id` owns on `monitor_id`, in this module's bar.
    fn parent_target(&self, parent_id: ModuleId, monitor_id: &MonitorId) -> PopupTarget {
        PopupTarget::new(parent_id, monitor_id.clone()).with_bar(self.ctx.bar().clone())
    }

    pub(super) fn dispatch_outcome_buffer(&self, monitor_id: &MonitorId, outcome: &RenderOutcome) {
        if let Some((buffer, position)) = outcome.buffer().cloned() {
            let surface = self.ctx.surface();
            let parent = self
                .ctx
                .parent_id()
                .map(|pid| surface_parent_for(self.parent_target(pid, monitor_id), surface));
            self.ctx.surface_manager().submit_child_buffer(
                ModuleFrame::new(
                    self.ctx.id(),
                    monitor_id.clone(),
                    PlacedBuffer::new(position, buffer),
                )
                .with_bar(self.ctx.bar().clone()),
                parent,
            );
        }
    }
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    pub(crate) fn dispatch_render_outcome(
        &mut self,
        monitor_id: &MonitorId,
        outcome: &RenderOutcome,
    ) {
        self.dispatch_outcome_layouts(monitor_id, outcome);
        self.dispatch_outcome_buffer(monitor_id, outcome);
        // The floating surface this module's own popup/panel nests inside
        // (decision 7), if any — the same embedding site
        // `dispatch_outcome_buffer` just used to parent this module's own
        // subsurface, since a module opening its own popup while itself
        // embedded in someone else's is exactly what nests a popup.
        let floating_parent = self.ctx.parent_id().and_then(|pid| {
            match surface_parent_for(self.parent_target(pid, monitor_id), self.ctx.surface()) {
                SurfaceParent::Bar => None,
                SurfaceParent::Floating(kind) => Some(kind),
            }
        });
        let mut floating = FloatingDispatcher {
            display_sender: self.ctx.display_sender(),
            bar: self.ctx.bar(),
            module_id: self.ctx.id(),
            canvas_factory: &mut self.services.canvas_factory,
            stats: self.ctx.stats(),
            scale: outcome.scale(),
            monitor_id,
            parent: floating_parent,
        };
        floating.popups(&mut self.popup_render_trees, outcome);
        floating.panels(&mut self.panel_render_trees, outcome);
        floating.tooltips(&mut self.tooltip_render_trees, outcome);
    }
}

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
        let Some((buffer, _, took)) = paint_timed(
            node,
            Some(node.rect()),
            ScaledCanvasFactory::new(self.canvas_factory, self.scale),
        ) else {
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
