use super::monitor_sizes::Redraw;
use super::runner::EventLoop;
use crate::domain::{LayoutContext, RenderOutcome};
use crate::ports::{BarView, LayoutEventSender};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_primitives::geometry::Scale;
use cranky_primitives::{
    ChildBounds, ModuleId, ModuleKey, MonitorFocus, MonitorId, SizeConstraint,
};
use cranky_render::layout_engine::domain::DisplayCommandSender;
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::vdom::domain::InteractionContext;
use cranky_render::vdom::domain::UiCommandSender;
use cranky_render::vdom::domain::styling_bridge::TreeRole;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// What every monitor of one render pass is rendered with: the bounds the parent gives the
/// module on each monitor, the failures of its own children, and each monitor's bar-tree layout
/// engine.
struct RenderPass<'a, E> {
    layouts: &'a HashMap<MonitorId, ChildBounds>,
    child_errors: &'a HashMap<ModuleKey, String>,
    layout_engines: &'a mut HashMap<MonitorId, E>,
}

/// The remarks that may follow the reason a child module failed.
const FAILED_MODULE_REMARKS: [&str; 2] =
    ["it was like that when I got here.", "do not look at me."];

/// The engines that lay out popup, panel and tooltip content, new for each render.
fn floating_engines<E: LayoutEnginePort + Default>() -> [E; 3] {
    [E::default(), E::default(), E::default()]
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    pub(crate) fn render_all_monitors<E: LayoutEnginePort + Default>(
        &mut self,
        layout_engines: &mut HashMap<MonitorId, E>,
    ) {
        self.redraw(layout_engines, &Redraw::All);
    }

    /// Renders the module again on the monitors `redraw` names, of those it covers.
    pub(super) fn redraw<E: LayoutEnginePort + Default>(
        &mut self,
        layout_engines: &mut HashMap<MonitorId, E>,
        redraw: &Redraw,
    ) {
        if matches!(redraw, Redraw::Nothing) {
            return;
        }
        let started = Instant::now();
        let layouts: HashMap<MonitorId, ChildBounds> = self.ctx.rxs_mut().0.borrow().clone();
        let monitors = self.discover_monitors(&layouts);
        self.forget_gone_monitors(layout_engines, &monitors);

        let child_errors = self.child_errors();
        let mut pass = RenderPass {
            layouts: &layouts,
            child_errors: &child_errors,
            layout_engines,
        };
        for monitor_id in monitors
            .into_iter()
            .filter(|monitor| redraw.covers(monitor))
        {
            self.render_and_dispatch(&mut pass, &monitor_id);
        }
        self.refresh_cursor();

        log_ui_updated(self.ctx.id(), started);
    }

    /// Drops the layout engine, pipeline state, floating trees, child-layout flag and pointer
    /// state of every monitor not in `monitors`.
    ///
    /// `layout_engines` and `self.render_pipeline` are both keyed by
    /// monitor and only ever grow (`.entry().or_insert_with()` /
    /// `.insert()`) — nothing else removes an entry when a monitor
    /// disconnects. `monitors` is the current, authoritative set for this
    /// pass, so anything outside it is for a monitor that's gone.
    fn forget_gone_monitors<E>(
        &mut self,
        layout_engines: &mut HashMap<MonitorId, E>,
        monitors: &[MonitorId],
    ) {
        let live: HashSet<MonitorId> = monitors.iter().cloned().collect();
        layout_engines.retain(|id, _| live.contains(id));
        self.render_pipeline.retain_monitors(&live);
        self.popup_render_trees.retain(|id, _| live.contains(id));
        self.panel_render_trees.retain(|id, _| live.contains(id));
        self.tooltip_render_trees.retain(|id, _| live.contains(id));
        self.popup_offsets.retain(|id, _| live.contains(id));
        self.child_layouts_present.retain(|id, _| live.contains(id));
        self.surface_sizes_used.retain(|id, _| live.contains(id));
        self.pointer_handler.retain_monitors(&live);
    }

    /// The reasons this module's own children failed to spawn, by child.
    pub(super) fn child_errors(&self) -> HashMap<ModuleKey, String> {
        let self_id = self.ctx.id();
        let wording = self.ctx.hub().config_rx().borrow().wording();
        self.ctx
            .hub()
            .module_errors_rx()
            .borrow()
            .iter()
            .filter(|(site, _)| site.parent() == Some(self_id))
            .map(|(site, reason)| {
                let reason = wording.say(reason, &FAILED_MODULE_REMARKS);
                (site.key().clone(), reason)
            })
            .collect()
    }

    /// Renders `monitor_id` and dispatches the outcome, if the render produced one.
    fn render_and_dispatch<E: LayoutEnginePort + Default>(
        &mut self,
        pass: &mut RenderPass<'_, E>,
        monitor_id: &MonitorId,
    ) {
        let Some(outcome) = self.render_monitor(pass, monitor_id) else {
            return;
        };
        self.dispatch_render_outcome(monitor_id, &outcome);
    }

    /// Runs the diff, layout and paint phases on `monitor_id`, with what the hub and the
    /// pointer state say about that monitor now.
    fn render_monitor<E: LayoutEnginePort + Default>(
        &mut self,
        pass: &mut RenderPass<'_, E>,
        monitor_id: &MonitorId,
    ) -> Option<RenderOutcome> {
        let current = pass.layouts.get(monitor_id).copied();
        let module_sizes_guard = self.ctx.hub().module_sizes_rx().borrow().clone();
        let bar_view = self.bar_view_to_render(monitor_id);
        // Fresh per render, never cached: popup/panel content doesn't
        // need incremental diffing the way the bar tree does, and two
        // separate instances keep an open popup and an open panel from
        // diffing against each other's layout state.
        let [mut popup_engine, mut panel_engine, mut tooltip_engine] = floating_engines::<E>();
        let layout_ctx = LayoutContext {
            monitor_id,
            bar_view: &bar_view,
            tree_role: self.tree_role(),
            scale: self.monitor_scale(monitor_id),
            style_resolver: self.services.style_resolver.as_ref(),
            images: self.services.images.as_ref(),
            child_errors: pass.child_errors,
            current_bounds: current.map(|bounds| bounds.rect()),
            current_constraint: constraint_of(current),
            current_child_sizes: module_sizes_guard.get(monitor_id),
            interaction_context: Some(self.interaction_on(monitor_id, &bar_view)),
            scroll_positions: &mut self.pointer_handler.scrolls,
            canvas_factory: &mut self.services.canvas_factory,
            layout_engine: pass.layout_engines.entry(monitor_id.clone()).or_default(),
            popup_layout_engine: &mut popup_engine,
            panel_layout_engine: &mut panel_engine,
            tooltip_layout_engine: &mut tooltip_engine,
        };
        self.render_pipeline
            .render((&*self.port, &*self.services.vdom_diff), layout_ctx)
    }

    /// A module no other module places or embeds is its bar's root.
    pub(super) const fn tree_role(&self) -> TreeRole {
        if self.ctx.parent_id().is_some() {
            TreeRole::Placed
        } else {
            TreeRole::BarRoot
        }
    }

    /// [`Self::bar_view_on`] for a render, recording the surface size it is given.
    fn bar_view_to_render(&mut self, monitor_id: &MonitorId) -> BarView {
        let view = self.bar_view_on(monitor_id);
        self.surface_sizes_used
            .insert(monitor_id.clone(), view.on_screen());
        view
    }

    /// The bar this module sits in as `monitor_id` shows it now: the configuration's bar with the
    /// rules that match the monitor and its focus merged over it, which the script's `bar`
    /// describes while it renders.
    pub(super) fn bar_view_on(&self, monitor_id: &MonitorId) -> BarView {
        let hub = self.ctx.hub();
        let focus = hub.hyprland_rx().borrow().focus_of(monitor_id.as_str());
        let config_rx = hub.config_rx();
        let name = self.ctx.bar();
        let view = {
            let config = config_rx.borrow();
            config.bars().get(name).map_or_else(
                || BarView::in_config(&config, name),
                |bar| BarView::on_monitor(bar, monitor_id, focus),
            )
        };
        view.in_variant(self.ctx.monitors().variant().clone())
            .with_on_screen(self.on_screen_size(monitor_id))
    }

    /// The hovered, pressed and focused nodes on `monitor_id`, whether Hyprland focuses it, and the
    /// edge and orientation of `bar`, the bar the module sits in.
    fn interaction_on(&self, monitor_id: &MonitorId, bar: &BarView) -> InteractionContext {
        let monitor_focus = MonitorFocus::from(
            self.ctx
                .hub()
                .hyprland_rx()
                .borrow()
                .focused_monitor()
                .is_some_and(|focused| focused.as_str() == monitor_id.as_str()),
        );
        let context = self
            .pointer_handler
            .interaction_context(monitor_id, monitor_focus);
        bar.edge().map_or_else(
            || context.clone().with_centred_bar(bar.orientation()),
            |edge| context.clone().with_bar_edge(edge),
        )
    }

    /// The scale Wayland reports for `monitor_id`, 1 when it reports none.
    pub(super) fn monitor_scale(&self, monitor_id: &MonitorId) -> Scale {
        self.ctx
            .hub()
            .monitor_scales_rx()
            .borrow()
            .get(monitor_id)
            .copied()
            .unwrap_or_else(|| Scale::new(1.0))
    }
}

/// The space a module may take within the bounds its parent gave it, unconstrained before any.
fn constraint_of(bounds: Option<ChildBounds>) -> SizeConstraint {
    bounds.map_or(SizeConstraint::none(), |bounds| bounds.constraint())
}

/// Logs a render pass of module `module` that began at `started`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_ui_updated(module: ModuleId, started: Instant) {
    tracing::debug!(
        module = %module,
        duration_ms = started.elapsed().as_millis(),
        duration_micros = started.elapsed().as_micros(),
        "Module UI updated"
    );
}
