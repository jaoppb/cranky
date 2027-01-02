//! The diff and paint phases of the pipeline, and the text measurer the layout phase uses.
//!
//! The diff phase renders the script and decides whether anything changed enough to need a new
//! layout, the paint phase paints a laid-out tree into a buffer of physical pixels at the
//! monitor's scale, and the measurer also answers embedded child modules' sizes.
use super::context::{DiffInput, PipelineDiff};
use super::pass_log::PassSite;
use super::pipeline::RenderPipeline;
use crate::domain::Change;
use crate::domain::stats::{ModuleStats, PassEnd, PassTimings, ScriptErrorKind, Segment, Stage};
use crate::ports::{AnyModulePort, RenderContext, empty_flex};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_canvas::ports::draw::PaintTarget;
use cranky_canvas::ports::text::Font;
use cranky_canvas::ports::text::TextFont;
use cranky_canvas::ports::text::TextMeasurer;
use cranky_canvas::ports::text::WrappedText;
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_primitives::numeric::{f32_to_u32, f64_to_f32};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{ChildSizesMap, ModuleKey, MonitorId};
use cranky_render::layout_engine::domain::RenderNode;
use cranky_render::vdom::domain::VNode;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The result of `work` and how long it took.
pub(super) fn timed<T>(work: impl FnOnce() -> T) -> (T, Duration) {
    let started = Instant::now();
    let result = work();
    (result, started.elapsed())
}

/// `timed`, with the module marked as in `stage` while `work` runs.
pub(super) fn timed_in<T>(
    stats: &Arc<ModuleStats>,
    stage: Stage,
    work: impl FnOnce() -> T,
) -> (T, Duration) {
    let _stage = stats.enter(stage);
    timed(work)
}

#[must_use]
pub(crate) fn diff_pipeline(
    pipeline: &RenderPipeline,
    port: &dyn AnyModulePort,
    input: DiffInput<'_>,
) -> Option<PipelineDiff> {
    let monitor_id = input.monitor_id;
    let (new_vdom, script) = render_script(pipeline, port, &input)?;
    let declared_sheets = port.library_record().declared_count();
    let (diff, compared) = timed_in(pipeline.stats(), Stage::Diff, || {
        compare(pipeline, &input, (new_vdom, declared_sheets))
    });
    let timings = PassTimings::default()
        .with(Segment::Script, script)
        .with(Segment::Diff, compared);
    if !diff.vdom_dirty() && !diff.bounds_changed() && !diff.child_sizes_changed() {
        pipeline.stats().record_skipped(monitor_id, &timings);
        log_render_skipped(monitor_id);
        PassSite::new(pipeline.label(), monitor_id).log(&timings, PassEnd::Skipped);
        return None;
    }
    Some(PipelineDiff { timings, ..diff })
}

/// The tree the script renders for the input's monitor and how long that took.
///
/// A failed `render()` is counted as a script error. It leaves the last frame of the monitor
/// standing (`None`, no pass counted) and, when the monitor has none yet, gives the empty flex.
fn render_script(
    pipeline: &RenderPipeline,
    port: &dyn AnyModulePort,
    input: &DiffInput<'_>,
) -> Option<(VNode, Duration)> {
    let (rendered, script) = timed_in(pipeline.stats(), Stage::Script, || {
        port.try_render(&RenderContext::new(input.monitor_id, input.bar))
    });
    let Ok(vdom) = rendered else {
        return failed_render_fallback(pipeline, input).map(|vdom| (vdom, script));
    };
    Some((vdom, script))
}

/// What a failed `render()` leaves: nothing when the monitor already has a frame, else the empty
/// flex. The failure is counted either way.
fn failed_render_fallback(pipeline: &RenderPipeline, input: &DiffInput<'_>) -> Option<VNode> {
    pipeline
        .stats()
        .record_script_error(ScriptErrorKind::Render);
    let has_frame = pipeline.render_trees().contains_key(input.monitor_id);
    (!has_frame).then(empty_flex)
}

/// What differs between the script's `new_vdom` and the last render on the input's monitor.
fn compare(
    pipeline: &RenderPipeline,
    input: &DiffInput<'_>,
    (new_vdom, declared_sheets): (VNode, usize),
) -> PipelineDiff {
    let restyled = declared_sheets != pipeline.styled_sheets(input.monitor_id);
    PipelineDiff {
        declared_sheets,
        vdom: Change::from(restyled || vdom_dirty(pipeline, input, &new_vdom)),
        bounds: Change::from(bounds_changed(pipeline, input)),
        child_sizes: Change::from(child_sizes_changed(pipeline, input)),
        new_vdom,
        timings: PassTimings::default(),
    }
}

/// Whether the tree must be styled and laid out again on the input's monitor: the script's tree
/// differs from the last one, the interaction that restyles it changed, a picture it names changed state, or no tree was
/// laid out there yet.
fn vdom_dirty(pipeline: &RenderPipeline, input: &DiffInput<'_>, new_vdom: &VNode) -> bool {
    let monitor_id = input.monitor_id;
    let diff_result = input
        .vdom_diff
        .diff(pipeline.vdom_trees().get(monitor_id), new_vdom);
    let interaction_changed = pipeline
        .last_interactions()
        .get(monitor_id)
        .map(Option::as_ref)
        != Some(input.interaction);
    !diff_result.is_unchanged()
        || interaction_changed
        || !pipeline.render_trees().contains_key(monitor_id)
        || images_stale(pipeline, input)
}

/// Whether the store answers differently, for any source the last layout on the input's monitor
/// used, than it did then: a load ended, or a failure is old enough to be tried again.
fn images_stale(pipeline: &RenderPipeline, input: &DiffInput<'_>) -> bool {
    pipeline
        .image_uses()
        .get(input.monitor_id)
        .is_some_and(|uses| {
            uses.iter()
                .any(|(src, status)| input.images.status(src) != *status)
        })
}

/// Whether the module is placed differently on the input's monitor than when it was last painted.
fn bounds_changed(pipeline: &RenderPipeline, input: &DiffInput<'_>) -> bool {
    input.bounds != pipeline.rendered_bounds().get(input.monitor_id).copied()
}

/// Whether the sizes the embedded children reported differ from those of the last layout on the
/// input's monitor.
fn child_sizes_changed(pipeline: &RenderPipeline, input: &DiffInput<'_>) -> bool {
    let current_child_sizes_owned = input.child_sizes.cloned();
    pipeline.last_child_sizes().get(input.monitor_id) != Some(&current_child_sizes_owned)
}

/// Logs that nothing changed on `monitor_id`, so no phase after the diff runs.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_render_skipped(monitor_id: &MonitorId) {
    tracing::trace!(
        monitor = %monitor_id,
        "VDOM, bounds, child sizes, and interaction unchanged; skipping style resolution, layout, and canvas render"
    );
}

/// A canvas factory together with the output scale of the monitor its canvases paint for.
#[derive(Debug)]
pub(crate) struct ScaledCanvasFactory<'a, F: CanvasFactory> {
    factory: &'a mut F,
    scale: Scale,
}

impl<'a, F: CanvasFactory> ScaledCanvasFactory<'a, F> {
    #[must_use]
    pub(crate) const fn new(factory: &'a mut F, scale: Scale) -> Self {
        Self { factory, scale }
    }
}

/// Paints the floating content `node` (a popup's, panel's or tooltip's) at `scale` into a buffer
/// of its own: the buffer and the time it took, or `None` when the node has no area.
///
/// The one paint path of floating content, which the event loop shows.
#[must_use]
pub fn paint_floating<F: CanvasFactory>(
    node: &RenderNode,
    canvas_factory: &mut F,
    scale: Scale,
) -> Option<(RenderBuffer, Duration)> {
    let canvases = ScaledCanvasFactory::new(canvas_factory, scale);
    paint_timed(node, Some(node.rect()), canvases).map(|(buffer, _, took)| (buffer, took))
}

/// `paint_pipeline` with the time it took to make the buffer; `None`, with nothing to time, when
/// there are no bounds to paint into.
pub(crate) fn paint_timed<F: CanvasFactory>(
    render_node: &RenderNode,
    current_bounds: Option<Rect>,
    canvases: ScaledCanvasFactory<'_, F>,
) -> Option<(RenderBuffer, Position, Duration)> {
    let (painted, took) = timed(|| paint_pipeline(render_node, current_bounds, canvases));
    painted.map(|(buffer, position)| (buffer, position, took))
}

fn paint_pipeline<F: CanvasFactory>(
    render_node: &RenderNode,
    current_bounds: Option<Rect>,
    canvases: ScaledCanvasFactory<'_, F>,
) -> Option<(RenderBuffer, Position)> {
    let ScaledCanvasFactory {
        factory: canvas_factory,
        scale,
    } = canvases;
    let bounds = current_bounds.filter(|rect| rect.width() > 0 && rect.height() > 0)?;

    let w_f32 = f64_to_f32(f64::from(bounds.width()));
    let h_f32 = f64_to_f32(f64::from(bounds.height()));
    let phys_w = f32_to_u32((w_f32 * scale.value()).ceil().max(1.0));
    let phys_h = f32_to_u32((h_f32 * scale.value()).ceil().max(1.0));
    let phys_size = Size::new(phys_w, phys_h);

    let width = usize::try_from(phys_w).unwrap_or(0);
    let height = usize::try_from(phys_h).unwrap_or(0);
    let len = width.saturating_mul(height).saturating_mul(4);
    let mut data = vec![0u8; len];
    {
        let mut canvas = canvas_factory.create_canvas(
            PaintTarget::new(&mut data, phys_size, scale),
            Font::fallback(),
        );
        render_node.render_to_canvas(&mut canvas);
    }

    let render_buf = RenderBuffer::new(data, phys_size);
    let position = Position::new(bounds.x(), bounds.y());
    Some((render_buf, position))
}

pub(crate) struct ModuleSizeMeasurer<'a, M: TextMeasurer> {
    inner: M,
    child_sizes: Option<&'a ChildSizesMap>,
}

impl<'a, M: TextMeasurer> ModuleSizeMeasurer<'a, M> {
    #[must_use]
    pub(crate) const fn new(inner: M, child_sizes: Option<&'a ChildSizesMap>) -> Self {
        Self { inner, child_sizes }
    }
}

impl<M: TextMeasurer> TextMeasurer for ModuleSizeMeasurer<'_, M> {
    fn measure(&mut self, text: &str, font: TextFont<'_>) -> Size {
        self.inner.measure(text, font)
    }

    fn measure_wrapped(&mut self, text: WrappedText<'_>, width: Option<u32>) -> Size {
        self.inner.measure_wrapped(text, width)
    }

    fn measure_module(&self, key: &ModuleKey) -> Option<Size> {
        let size = self
            .child_sizes
            .and_then(|sizes| sizes.get_by_key_or_bare(key).copied());
        tracing::trace!(
            ?key,
            ?size,
            has_child_sizes = self.child_sizes.is_some(),
            "measure_module called"
        );
        size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_canvas::ports::text::LineLimit;
    use cranky_config::domain::{FontFamily, FontSize};

    /// Reports the font it was asked for: the family name's length wide and the size tall.
    struct FontEcho;
    impl TextMeasurer for FontEcho {
        fn measure(&mut self, text: &str, font: TextFont<'_>) -> Size {
            let family = font.family().map_or(0, |family| family.as_str().len());
            let width = family.saturating_mul(100).saturating_add(text.len());
            Size::new(
                u32::try_from(width).unwrap(),
                cranky_primitives::numeric::f32_to_u32(font.size().map_or(0.0, FontSize::value)),
            )
        }

        fn measure_wrapped(&mut self, text: WrappedText<'_>, width: Option<u32>) -> Size {
            Size::new(
                width.unwrap_or(0),
                u32::try_from(text.text().len()).unwrap(),
            )
        }
    }

    #[test]
    fn test_measure_wrapped_forwards_the_text_and_its_width() {
        let mut measurer = ModuleSizeMeasurer::new(FontEcho, None);
        let text = WrappedText::new("abc", TextFont::default(), LineLimit::Unlimited);
        assert_eq!(measurer.measure_wrapped(text, Some(80)), Size::new(80, 3));
    }

    #[test]
    fn test_measure_forwards_the_text_and_its_font_to_the_inner_measurer() {
        let mut measurer = ModuleSizeMeasurer::new(FontEcho, None);
        let family = FontFamily::new("serif".to_string());
        assert_eq!(
            measurer.measure(
                "ab",
                TextFont::new(Some(&family), Some(FontSize::new(19.0)))
            ),
            Size::new(502, 19)
        );
    }
}
