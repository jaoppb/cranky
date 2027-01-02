//! Layout of the floating content (popup, panel, tooltip) open in a module's tree: the layout pass
//! and per-monitor cache all three kinds share, then each kind's own content and its anchor.
use super::super::phases::ModuleSizeMeasurer;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_canvas::ports::text::Font;
use cranky_primitives::geometry::{Position, Rect, Scale};
use cranky_primitives::{ChildSizesMap, MonitorId, PopupOffset, SizeConstraint};
use cranky_render::layout_engine::domain::popup::{ActivePanel, AnchoredPopup};
use cranky_render::layout_engine::domain::{LayoutError, LayoutRoot, RenderNode, StyledNode};
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::vdom::domain::{
    InteractionContext, NodePath, NodeRef, SurfaceSpace, resolve_segment,
};
use std::collections::HashMap;

/// Last laid-out floating content per monitor, with its child-size snapshot.
///
/// An embedded module's host box is measured from what the child reported,
/// so the same content under different reports is a different layout.
pub type FloatingCache = HashMap<MonitorId, (StyledNode, Option<ChildSizesMap>, RenderNode)>;

/// One floating kind's layout engine, with the cache of what it last laid out.
///
/// Each kind has its own of both, so laying out one never disturbs another's.
pub struct FloatingEngine<'a, E: LayoutEnginePort> {
    pub(crate) engine: &'a mut E,
    pub(crate) cache: &'a mut FloatingCache,
}

impl<E: LayoutEnginePort> std::fmt::Debug for FloatingEngine<'_, E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FloatingEngine")
            .finish_non_exhaustive()
    }
}

impl<'a, E: LayoutEnginePort> FloatingEngine<'a, E> {
    /// `engine` laying out one floating kind, with that kind's `cache`.
    pub(crate) const fn new(engine: &'a mut E, cache: &'a mut FloatingCache) -> Self {
        Self { engine, cache }
    }
}

/// What every floating kind is laid out with on one monitor during one render.
pub struct FloatingPass<'a, F: CanvasFactory> {
    pub(crate) monitor_id: &'a MonitorId,
    pub(crate) canvas_factory: &'a mut F,
    pub(crate) scale: Scale,
    pub(crate) current_child_sizes: Option<&'a ChildSizesMap>,
    /// The hovered, pressed and focused nodes on the monitor; the hovered one picks the tooltip.
    pub(crate) interaction: Option<&'a InteractionContext>,
}

impl<F: CanvasFactory> std::fmt::Debug for FloatingPass<'_, F> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FloatingPass")
            .finish_non_exhaustive()
    }
}

/// Lays out one piece of floating content (a popup's, panel's or tooltip's)
/// with the pipeline's own measurer, scale and font fallback — shared by all
/// three so hit-testing and painting always agree, whichever kind it is.
pub(super) fn layout_floating_content<F: CanvasFactory, E: LayoutEnginePort>(
    layout_engine: &mut E,
    pass: &mut FloatingPass<'_, F>,
    content: &StyledNode,
) -> Option<RenderNode> {
    let measurer_inner = pass
        .canvas_factory
        .create_text_measurer(pass.scale, Font::fallback());
    let mut measurer = ModuleSizeMeasurer::new(measurer_inner, pass.current_child_sizes);
    match layout_engine.calculate_layout(
        LayoutRoot::new(content.clone(), Position::new(0, 0), SizeConstraint::none()),
        &mut measurer,
    ) {
        Ok(node) => Some(node),
        Err(error) => {
            log_layout_failed(&error);
            None
        }
    }
}

/// Logs a floating layout pass that failed with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_layout_failed(error: &LayoutError) {
    tracing::error!(err = ?error, "Floating content layout calculation failed");
}

/// `layout_floating_content`, but skips the taffy pass entirely when
/// `content` compares equal to whatever was last laid out for this kind on
/// this monitor — a popup/panel/tooltip left open and unchanged otherwise
/// pays a full layout + clone on every render where anything else (a
/// sibling module's size, say) is what's actually dirty.
pub(super) fn layout_floating_content_cached<F: CanvasFactory, E: LayoutEnginePort>(
    engine: FloatingEngine<'_, E>,
    pass: &mut FloatingPass<'_, F>,
    content: &StyledNode,
) -> Option<RenderNode> {
    let FloatingEngine {
        engine: layout_engine,
        cache,
    } = engine;
    if let Some((cached_content, cached_sizes, cached_node)) = cache.get(pass.monitor_id)
        && cached_content == content
        && cached_sizes.as_ref() == pass.current_child_sizes
    {
        return Some(cached_node.clone());
    }
    let node = layout_floating_content(layout_engine, pass, content)?;
    cache.insert(
        pass.monitor_id.clone(),
        (
            content.clone(),
            pass.current_child_sizes.cloned(),
            node.clone(),
        ),
    );
    Some(node)
}

/// The pipeline's layout of an open popup: its anchor (on the parent's own
/// tree), the laid-out content, and the offset the script requested.
#[derive(Debug, Clone, PartialEq)]
pub struct PopupRenderLayout {
    anchor_rect: Rect,
    node: RenderNode,
    offset: Option<PopupOffset>,
}

impl PopupRenderLayout {
    #[must_use]
    pub(crate) const fn anchor_rect(&self) -> Rect {
        self.anchor_rect
    }

    pub(super) const fn node_mut(&mut self) -> &mut RenderNode {
        &mut self.node
    }

    /// The popup's content as laid out, positioned from the popup's own origin.
    #[must_use]
    pub const fn node(&self) -> &RenderNode {
        &self.node
    }

    #[must_use]
    pub(crate) const fn offset(&self) -> Option<PopupOffset> {
        self.offset
    }
}

/// Lays out an anchored popup's content with the pipeline's own measurer,
/// scale and font fallback — the single layout pass that both hit-testing
/// and painting now read from.
pub(super) fn layout_popup<F: CanvasFactory, E: LayoutEnginePort>(
    anchored: &AnchoredPopup<'_>,
    engine: FloatingEngine<'_, E>,
    pass: &mut FloatingPass<'_, F>,
) -> Option<PopupRenderLayout> {
    let node = layout_floating_content_cached(engine, pass, anchored.layout())?;
    Some(PopupRenderLayout {
        anchor_rect: *anchored.anchor_rect(),
        node,
        offset: anchored.popup().offset(),
    })
}

/// Lays out an active panel's content the same way `layout_popup` does.
pub(super) fn layout_panel<F: CanvasFactory, E: LayoutEnginePort>(
    active: &ActivePanel<'_>,
    engine: FloatingEngine<'_, E>,
    pass: &mut FloatingPass<'_, F>,
) -> Option<RenderNode> {
    layout_floating_content_cached(engine, pass, active.layout())
}

/// The laid-out trees a hover can land on.
#[derive(Clone, Copy)]
pub(super) struct HoverTrees<'a> {
    pub(super) bar: &'a RenderNode,
    pub(super) popup: Option<&'a RenderNode>,
    pub(super) panel: Option<&'a RenderNode>,
}

impl<'a> HoverTrees<'a> {
    /// Picks the render tree that owns the hover, so the tooltip lookup walks
    /// the same surface the hover actually happened on.
    const fn hovered(self, surface: SurfaceSpace) -> Option<&'a RenderNode> {
        match surface {
            SurfaceSpace::Bar => Some(self.bar),
            SurfaceSpace::Popup => self.popup,
            SurfaceSpace::Panel => self.panel,
            // A tooltip cannot itself own the hover that opens a tooltip —
            // tooltip content isn't hit-tested (it receives no pointer events).
            SurfaceSpace::Tooltip => None,
        }
    }
}

/// Turns a captured `NodeRef` into a concrete `NodePath` in `root`, or
/// `None` if one of its keyed levels can no longer be found there. This is
/// `styling_bridge::anchor`'s resolver, restated over an already-laid-out
/// `RenderNode` tree instead of a `VNode` one, since that's what the
/// pipeline has in hand by the time it lays out the tooltip.
fn resolve_node_ref(root: &RenderNode, node_ref: &NodeRef) -> Option<NodePath> {
    let mut node = root;
    let mut path = NodePath::root_in(node_ref.relative_path().surface());
    for segment in node_ref.anchor() {
        (node, path) = resolve_segment(node, path, segment)?;
    }
    Some(path.extend(node_ref.relative_path()))
}

/// Resolves whichever tooltip is active for the current hover, and lays it
/// out. Mirrors `PointerHandler`'s old `hit.iter().rev().find_map(|n|
/// n.tooltip())` — the deepest node on the hovered path that carries a
/// tooltip wins — but works from the hovered `NodeRef` against the
/// already-laid-out trees instead of a hit-test result, since the pipeline
/// never hit-tests.
pub(super) fn layout_tooltip<F: CanvasFactory, E: LayoutEnginePort>(
    trees: HoverTrees<'_>,
    engine: FloatingEngine<'_, E>,
    pass: &mut FloatingPass<'_, F>,
) -> Option<RenderNode> {
    let hovered_ref = pass.interaction?.hovered()?;
    let tree = trees.hovered(hovered_ref.relative_path().surface())?;
    let hovered_path = resolve_node_ref(tree, hovered_ref)?;
    let tooltip = tree.find_tooltip_along(&hovered_path)?;
    layout_floating_content_cached(engine, pass, tooltip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::MockCanvasFactory;
    use cranky_canvas::ports::text::TextMeasurer;
    use cranky_primitives::geometry::{Rect, Size};
    use cranky_render::layout_engine::domain::{NodePath, SurfaceSpace};
    use cranky_render::styling::domain::ComputedStyle;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Records how many times a layout pass actually ran, so the cache's
    /// "skip the taffy call on an unchanged node" behavior is directly
    /// observable instead of inferred from timing.
    struct CountingEngine {
        calls: Arc<AtomicUsize>,
    }

    impl LayoutEnginePort for CountingEngine {
        fn calculate_layout(
            &mut self,
            _root: LayoutRoot,
            _measurer: &mut dyn TextMeasurer,
        ) -> Result<RenderNode, LayoutError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(RenderNode::Rect {
                path: NodePath::root_in(SurfaceSpace::Tooltip),
                node_key: None,
                rect: Rect::new(Position::new(0, 0), Size::new(10, 10)),
                style: ComputedStyle::default(),
                on_click: None,
                on_hover: None,
                tooltip: None,
                popup: None,
                panel: None,
            })
        }
    }

    fn pass<'a>(
        monitor_id: &'a MonitorId,
        canvas_factory: &'a mut MockCanvasFactory,
        current_child_sizes: Option<&'a ChildSizesMap>,
    ) -> FloatingPass<'a, MockCanvasFactory> {
        FloatingPass {
            monitor_id,
            canvas_factory,
            scale: Scale::new(1.0),
            current_child_sizes,
            interaction: None,
        }
    }

    fn text_node(text: &str) -> StyledNode {
        StyledNode::Text {
            path: NodePath::root_in(SurfaceSpace::Tooltip),
            node_key: None,
            text: cranky_render::vdom::domain::TextContent::new(text.to_string()),
            style: ComputedStyle::default(),
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// A counting engine and its cache, laying content out on DP-1.
    struct CachedLayouts {
        calls: Arc<AtomicUsize>,
        engine: CountingEngine,
        cache: FloatingCache,
    }

    impl CachedLayouts {
        fn new() -> Self {
            let calls = Arc::new(AtomicUsize::new(0));
            let engine = CountingEngine {
                calls: calls.clone(),
            };
            Self {
                calls,
                engine,
                cache: HashMap::new(),
            }
        }

        /// Lays `content` out under the child `sizes`, and returns how many layout passes ran
        /// so far.
        fn lay_out(&mut self, content: &StyledNode, sizes: Option<&ChildSizesMap>) -> usize {
            let monitor_id = MonitorId::new("DP-1");
            let mut canvas_factory = MockCanvasFactory;
            layout_floating_content_cached(
                FloatingEngine::new(&mut self.engine, &mut self.cache),
                &mut pass(&monitor_id, &mut canvas_factory, sizes),
                content,
            );
            self.calls.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn test_cached_layout_skips_recompute_for_unchanged_content() {
        let mut layouts = CachedLayouts::new();
        let content = text_node("unchanged");

        assert_eq!(
            layouts.lay_out(&content, None),
            1,
            "first call must run a real layout pass"
        );

        // Something else on the render changed (simulated by re-invoking
        // with byte-identical content) — the floating content itself did
        // not, so this must be a cache hit, not a second taffy pass.
        assert_eq!(
            layouts.lay_out(&content, None),
            1,
            "unchanged content must not re-run layout"
        );
    }

    /// Issue #9 regression: identical content whose embedded child has since
    /// reported (or changed) a size must be laid out again — the host box is
    /// measured from that report. A stale hit left the host unsettled
    /// forever, so the gate never opened and the popup never appeared.
    #[test]
    fn test_cached_layout_recomputes_when_child_sizes_change() {
        use cranky_primitives::{ChildReport, ModuleKey, ModuleName};

        let mut layouts = CachedLayouts::new();
        let content = text_node("popup with an embedded calendar");
        assert_eq!(layouts.lay_out(&content, None), 1);

        let mut sizes = ChildSizesMap::new();
        sizes.insert_report(
            ModuleKey::from_name(
                cranky_primitives::BarName::main(),
                ModuleName::new("calendar"),
            ),
            ChildReport::new(Size::new(240, 215), Some(280)),
        );
        layouts.lay_out(&content, Some(&sizes));
        assert_eq!(
            layouts.lay_out(&content, Some(&sizes)),
            2,
            "a new child report must re-run layout once, then hit the cache"
        );
    }

    #[test]
    fn test_cached_layout_recomputes_for_changed_content() {
        let mut layouts = CachedLayouts::new();
        assert_eq!(layouts.lay_out(&text_node("first"), None), 1);
        assert_eq!(
            layouts.lay_out(&text_node("second"), None),
            2,
            "changed content must re-run layout"
        );
    }

    /// A layout engine that always fails.
    struct FailingEngine;

    impl LayoutEnginePort for FailingEngine {
        fn calculate_layout(
            &mut self,
            _root: LayoutRoot,
            _measurer: &mut dyn TextMeasurer,
        ) -> Result<RenderNode, LayoutError> {
            Err(LayoutError::EngineError("no layout".to_string()))
        }
    }

    /// A failed layout lays out nothing, caches nothing and is logged.
    #[test]
    fn test_failed_layout_is_logged_and_not_cached() {
        let mut canvas_factory = MockCanvasFactory;
        let mut cache = HashMap::new();
        let monitor_id = MonitorId::new("DP-1");
        let logs = cranky_test_utils::capture_logs(|| {
            let engine = FloatingEngine {
                engine: &mut FailingEngine,
                cache: &mut cache,
            };
            let mut pass = pass(&monitor_id, &mut canvas_factory, None);
            assert_eq!(
                layout_floating_content_cached(engine, &mut pass, &text_node("tip")),
                None
            );
        });
        assert!(cache.is_empty());
        assert!(logs.contains(
            "ERROR cranky_module_runtime::domain::render_pipeline::floating_phase::\
             content: Floating content layout calculation failed err=EngineError(\"no layout\")"
        ));
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl PopupRenderLayout {
        #[must_use]
        pub(crate) const fn new(
            anchor_rect: Rect,
            node: RenderNode,
            offset: Option<PopupOffset>,
        ) -> Self {
            Self {
                anchor_rect,
                node,
                offset,
            }
        }
    }
}
