//! Second pipeline phase: resolves styles, lays out the module's tree and its floating content,
//! and records any size change to report to the embedder.
use super::context::{LayoutContext, PipelineDiff};
use super::floating_phase::{
    FloatingEngine, FloatingEngines, FloatingLayouts, FloatingPass, apply_gate, layout_floating,
};
use super::outcome::{EmbedReport, PipelineLayout, SizeChange};
use super::phases::{ModuleSizeMeasurer, timed};
use super::pipeline::RenderPipeline;
use crate::domain::stats::Segment;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_canvas::ports::text::Font;
use cranky_events::core::SurfaceKind;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::{ChildModuleLayout, ChildReport, MonitorId};
use cranky_render::layout_engine::domain::{LayoutError, LayoutRoot, RenderNode, StyledNode};
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::vdom::domain::styling_bridge::StylePass;
use cranky_render::vdom::domain::{
    VNode, image_sources, resolve_image_sources, substitute_failed_modules,
};

/// Records what this layout reports to its embedder and returns the change,
/// if any: the unpinned size, not the pinned one (the embedder sizes the host
/// from it, so it must not depend on the width it chose), plus the width the
/// layout settled at.
fn report_size(
    pipeline: &mut RenderPipeline,
    monitor_id: &MonitorId,
    report: ChildReport,
) -> Option<SizeChange> {
    let size = *report.size();
    let settled_width = report.settled_width();
    let old_size = pipeline
        .sizes()
        .get(monitor_id)
        .copied()
        .unwrap_or(Size::new(0, 0));
    let settled_changed = pipeline.embed.settle(monitor_id, settled_width);
    if size == old_size && !settled_changed {
        return None;
    }
    pipeline.sizes_mut().insert(monitor_id.clone(), size);
    log_size_changed(monitor_id, &report, old_size);
    Some(SizeChange::new(old_size, size).with_settled_width(settled_width))
}

/// Logs that the module on `monitor_id` now reports `report`, up from `old_size`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_size_changed(monitor_id: &MonitorId, report: &ChildReport, old_size: Size) {
    let size = *report.size();
    let settled_width = report.settled_width();
    tracing::trace!(monitor = %monitor_id, ?size, ?old_size, ?settled_width, "Module size changed");
}

/// Records the tree and the child sizes and interaction it is laid out with as the last ones of
/// the context's monitor.
fn record_layout_inputs<F: CanvasFactory, E: LayoutEnginePort>(
    pipeline: &mut RenderPipeline,
    diff: &PipelineDiff,
    ctx: &LayoutContext<'_, F, E>,
) {
    let monitor_id = ctx.monitor_id;
    pipeline.restyle(monitor_id, diff.declared_sheets());
    pipeline
        .last_child_sizes_mut()
        .insert(monitor_id.clone(), ctx.current_child_sizes.cloned());
    pipeline
        .last_interactions_mut()
        .insert(monitor_id.clone(), ctx.interaction_context.clone());
    tracing::trace!(
        monitor = %monitor_id,
        vdom_dirty = diff.vdom_dirty(),
        bounds_changed = diff.bounds_changed(),
        child_sizes_changed = diff.child_sizes_changed(),
        "Updating layout for module"
    );

    pipeline
        .vdom_trees_mut()
        .insert(monitor_id.clone(), diff.new_vdom().clone());
}

/// `vdom` with its `ui.image` sources replaced by the pixels the store has now, recording what
/// the store answered for the monitor and holding the sources; `None` when the tree names none.
fn resolve_images<F: CanvasFactory, E: LayoutEnginePort>(
    pipeline: &mut RenderPipeline,
    vdom: &VNode,
    ctx: &LayoutContext<'_, F, E>,
) -> Option<VNode> {
    let sources = image_sources(vdom);
    if sources.is_empty() {
        pipeline.image_uses_mut().remove(ctx.monitor_id);
        pipeline.image_holds_mut().remove(ctx.monitor_id);
        return None;
    }
    // Held before any is looked up, so loading one of them cannot evict another.
    let hold = ctx.images.hold(sources);
    pipeline
        .image_holds_mut()
        .insert(ctx.monitor_id.clone(), hold);
    let (resolved, uses) = resolve_image_sources(vdom, ctx.images);
    pipeline
        .image_uses_mut()
        .insert(ctx.monitor_id.clone(), uses);
    Some(resolved)
}

/// Resolves the styles of `vdom`, with each failed child module replaced by its placeholder.
fn resolve_styles<F: CanvasFactory, E: LayoutEnginePort>(
    vdom: &VNode,
    ctx: &LayoutContext<'_, F, E>,
) -> StyledNode {
    let pass = StylePass::new(ctx.style_resolver, ctx.bar_view.home())
        .with_tree_role(ctx.tree_role)
        .with_interaction(ctx.interaction_context.as_ref());
    if ctx.child_errors.is_empty() {
        vdom.resolve_styles(&pass)
    } else {
        let substituted = substitute_failed_modules(vdom, ctx.bar_view.home(), ctx.child_errors);
        substituted.resolve_styles(&pass)
    }
}

/// Lays `styled_node` out within the context's constraint; `None`, logged, when the engine fails.
fn calculate_bar_layout<F: CanvasFactory, E: LayoutEnginePort>(
    styled_node: StyledNode,
    ctx: &mut LayoutContext<'_, F, E>,
) -> Option<RenderNode> {
    let growth = ctx.growth();
    let measurer_inner = ctx
        .canvas_factory
        .create_text_measurer(ctx.scale, Font::fallback());
    let mut measurer = ModuleSizeMeasurer::new(measurer_inner, ctx.current_child_sizes);

    let root = LayoutRoot::new(styled_node, Position::new(0, 0), ctx.current_constraint);
    let root = match growth {
        Some(axis) => root.growing(axis),
        None => root,
    };
    let render_node_res = ctx.layout_engine.calculate_layout(root, &mut measurer);

    match render_node_res {
        Ok(node) => Some(node),
        Err(error) => {
            log_layout_failed(ctx.monitor_id, &error);
            None
        }
    }
}

/// Logs that the module's tree on `monitor_id` is about to be styled.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_resolving_styles(monitor_id: &MonitorId) {
    tracing::trace!(monitor = %monitor_id, "Resolving styles for module VNode");
}

/// Logs a layout of the module's tree on `monitor_id` that failed with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_layout_failed(monitor_id: &MonitorId, error: &LayoutError) {
    tracing::error!(monitor = %monitor_id, err = ?error, "Module layout calculation failed");
}

/// The diffed tree with its image sources and styles resolved, timed as `layout.styles`.
fn styled_tree<F: CanvasFactory, E: LayoutEnginePort>(
    pipeline: &mut RenderPipeline,
    diff: &PipelineDiff,
    ctx: &LayoutContext<'_, F, E>,
) -> StyledNode {
    let (styled_node, took) = timed(|| {
        log_resolving_styles(ctx.monitor_id);
        let resolved = resolve_images(pipeline, diff.new_vdom(), ctx);
        resolve_styles(resolved.as_ref().unwrap_or_else(|| diff.new_vdom()), ctx)
    });
    pipeline.pass.set(Segment::LayoutStyles, took);
    styled_node
}

/// Lays the diffed tree out again and keeps it as the monitor's tree: the tree, its size change
/// and the modules it embeds; `None` when the layout fails.
fn relayout<F: CanvasFactory, E: LayoutEnginePort>(
    pipeline: &mut RenderPipeline,
    diff: &PipelineDiff,
    ctx: &mut LayoutContext<'_, F, E>,
) -> Option<(RenderNode, Option<SizeChange>, Vec<ChildModuleLayout>)> {
    let monitor_id = ctx.monitor_id;
    record_layout_inputs(pipeline, diff, ctx);
    let styled_node = styled_tree(pipeline, diff, ctx);
    let (render_node, took) = timed(|| calculate_bar_layout(styled_node, ctx));
    pipeline.pass.set(Segment::LayoutTree, took);
    let mut render_node = render_node?;
    let spot = (monitor_id, SurfaceKind::Bar);
    ctx.scroll_positions.apply(spot, &mut render_node);
    let child_layouts = render_node.collect_module_layouts();

    pipeline
        .render_trees_mut()
        .insert(monitor_id.clone(), render_node.clone());

    let size = ctx
        .layout_engine
        .intrinsic_size()
        .unwrap_or_else(|| *render_node.rect().size());
    let report = ChildReport::new(size, ctx.current_constraint.width());
    let size_change = report_size(pipeline, monitor_id, report);
    Some((render_node, size_change, child_layouts))
}

pub(crate) fn layout_pipeline<F: CanvasFactory, E: LayoutEnginePort>(
    pipeline: &mut RenderPipeline,
    diff: PipelineDiff,
    ctx: &mut LayoutContext<'_, F, E>,
) -> Option<PipelineLayout> {
    let monitor_id = ctx.monitor_id;
    let (render_node, size_change, mut child_layouts) =
        if diff.vdom_dirty() || diff.bounds_changed() || diff.child_sizes_changed() {
            relayout(pipeline, &diff, ctx)?
        } else {
            (
                pipeline.render_trees().get(monitor_id)?.clone(),
                None,
                Vec::new(),
            )
        };

    drop(diff);

    let floating = timed_floating_layouts(pipeline, &render_node, ctx);
    child_layouts.extend(floating.module_layouts());

    let rounds = pipeline.embed.gate_rounds_mut().entry(monitor_id.clone());
    let floating = apply_gate(floating, ctx.current_child_sizes, rounds);

    Some(PipelineLayout::new(
        render_node,
        floating,
        EmbedReport::new(size_change, child_layouts),
    ))
}

/// `floating_layouts`, timed as `layout.floating` when any content was laid out.
fn timed_floating_layouts<F: CanvasFactory, E: LayoutEnginePort>(
    pipeline: &mut RenderPipeline,
    render_node: &RenderNode,
    ctx: &mut LayoutContext<'_, F, E>,
) -> FloatingLayouts {
    let (floating, took) = timed(|| floating_layouts(pipeline, render_node, ctx));
    if floating.any_open() {
        pipeline.pass.set(Segment::LayoutFloating, took);
    }
    floating
}

/// Lays out the floating content open in `render_node`, each kind with its own engine and cache.
pub(super) fn floating_layouts<F: CanvasFactory, E: LayoutEnginePort>(
    pipeline: &mut RenderPipeline,
    render_node: &RenderNode,
    ctx: &mut LayoutContext<'_, F, E>,
) -> FloatingLayouts {
    let caches = pipeline.floating_content_caches_mut();
    let engines = FloatingEngines {
        popup: FloatingEngine::new(ctx.popup_layout_engine, caches.popup),
        panel: FloatingEngine::new(ctx.panel_layout_engine, caches.panel),
        tooltip: FloatingEngine::new(ctx.tooltip_layout_engine, caches.tooltip),
        scrolls: ctx.scroll_positions,
    };
    layout_floating(
        render_node,
        engines,
        &mut FloatingPass {
            monitor_id: ctx.monitor_id,
            canvas_factory: ctx.canvas_factory,
            scale: ctx.scale,
            current_child_sizes: ctx.current_child_sizes,
            interaction: ctx.interaction_context.as_ref(),
        },
    )
}
