//! Dispatches what one render produced: the monitors the actor covers, the layout events and
//! child buffer sent to the parent, and the popup, panel and tooltip display commands.
use super::floating::FloatingDispatcher;
use super::runner::EventLoop;
use crate::domain::{PopupRenderLayout, RenderOutcome};
use crate::ports::SurfaceParent;
use crate::ports::{LayoutEvent, LayoutEventSender};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::core::SurfaceKind;
use cranky_events::signals::SignalHub;
use cranky_primitives::render::{Measure, ModuleFrame, PlacedBuffer};
use cranky_primitives::{LayoutSurface, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{DisplayCommandSender, FloatingKind, PopupTarget};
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
    }

    /// Reports the module's new size on `monitor_id`, if the render changed it. Sent after the
    /// frame, so the display side holds the frame before the surface is resized for it.
    fn dispatch_outcome_size(&self, monitor_id: &MonitorId, outcome: &RenderOutcome) {
        if let Some(size_change) = outcome.size_change() {
            self.ctx
                .layout_sender()
                .send_layout_event(LayoutEvent::ModuleSizeChanged {
                    monitor_id: monitor_id.clone(),
                    module_id: self.ctx.id(),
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
            let placed = PlacedBuffer::new(position, buffer);
            let measure = outcome
                .size_change()
                .map_or(Measure::Kept, |_| Measure::Changed);
            self.submit_buffer(monitor_id, (placed, outcome.overhang(), measure));
        }
    }

    /// Sends the module's painted buffer on `monitor_id` to the surface it belongs in.
    pub(super) fn submit_buffer(
        &self,
        monitor_id: &MonitorId,
        (placed, overhang, measure): (PlacedBuffer, u32, Measure),
    ) {
        let surface = self.ctx.surface();
        let parent = self
            .ctx
            .parent_id()
            .map(|pid| surface_parent_for(self.parent_target(pid, monitor_id), surface));
        self.ctx.surface_manager().submit_child_buffer(
            ModuleFrame::new(self.ctx.id(), monitor_id.clone(), placed)
                .with_bar(self.ctx.bar().clone())
                .with_overhang(overhang)
                .with_measure(measure),
            parent,
        );
    }

    /// The floating surface this module's own popup or panel nests inside on `monitor_id`
    /// (decision 7), if any: the embedding site [`Self::submit_buffer`] parents its subsurface
    /// at, since a module opening its own popup while itself embedded in someone else's is
    /// exactly what nests a popup.
    fn floating_parent(&self, monitor_id: &MonitorId) -> Option<FloatingKind> {
        self.ctx.parent_id().and_then(|pid| {
            match surface_parent_for(self.parent_target(pid, monitor_id), self.ctx.surface()) {
                SurfaceParent::Bar => None,
                SurfaceParent::Floating(kind) => Some(kind),
            }
        })
    }

    /// Shows the popup or panel of `surface` on `monitor_id` again, as its cached tree stands
    /// now; nothing for the bar, which is not floating.
    pub(super) fn repaint_floating(&mut self, monitor_id: &MonitorId, surface: SurfaceKind) {
        let parent = self.floating_parent(monitor_id);
        let scale = self.monitor_scale(monitor_id);
        let offset = self.popup_offsets.get(monitor_id).copied();
        let (trees, offset) = match surface {
            SurfaceKind::Popup => (&self.popup_render_trees, offset),
            SurfaceKind::Panel => (&self.panel_render_trees, None),
            SurfaceKind::Bar => return,
        };
        let Some(shown) = trees.get(monitor_id) else {
            return;
        };
        let mut floating = FloatingDispatcher {
            display_sender: self.ctx.display_sender(),
            bar: self.ctx.bar(),
            module_id: self.ctx.id(),
            canvas_factory: &mut self.services.canvas_factory,
            stats: self.ctx.stats(),
            scale,
            monitor_id,
            parent,
        };
        floating.show_again(shown, (surface, offset));
    }

    /// Remembers where the popup on `monitor_id` was offset to, which a repaint shows it at.
    fn remember_popup_offset(&mut self, monitor_id: &MonitorId, outcome: &RenderOutcome) {
        match outcome.popup_layout().and_then(PopupRenderLayout::offset) {
            Some(offset) => self.popup_offsets.insert(monitor_id.clone(), offset),
            None => self.popup_offsets.remove(monitor_id),
        };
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
        self.dispatch_outcome_size(monitor_id, outcome);
        self.remember_popup_offset(monitor_id, outcome);
        let floating_parent = self.floating_parent(monitor_id);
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
