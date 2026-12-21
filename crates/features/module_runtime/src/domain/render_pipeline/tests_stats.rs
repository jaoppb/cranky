//! What the render pipeline counts: each counter moves on the event it names and on no other.
use super::pipeline::RenderPipeline;
use crate::domain::stats::Stage;
use crate::domain::{ModuleStats, MonitorStats, Segment};
use crate::ports::{
    AnyModulePort, InitContext, ModuleInitError, RenderContext, ScriptArgs, ScriptError,
};
use crate::test_support::{MockLayoutEngine, PipelineFixture, TestModulePort, process_monitor};
use cranky_canvas::ports::text::TextMeasurer;
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{FunctionName, MonitorId};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::{LayoutError, LayoutRoot, RenderNode};
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::vdom::domain::{ElementSelectors, Interactions, PopupSpec, TextContent, VNode};
use std::sync::Arc;
use std::time::Duration;

fn text(label: &str) -> VNode {
    VNode::new_text(
        TextContent::new(label.to_string()),
        ElementSelectors::default(),
        Interactions::default(),
    )
}

fn bounds(width: u32) -> Rect {
    Rect::new(Position::new(0, 0), Size::new(width, 10))
}

/// A pipeline counting into an entry the test can read.
fn counted() -> (RenderPipeline, Arc<ModuleStats>) {
    let stats = Arc::new(ModuleStats::new());
    (RenderPipeline::new().with_stats(Arc::clone(&stats)), stats)
}

fn row(stats: &ModuleStats, name: &str) -> MonitorStats {
    stats
        .snapshot()
        .remove(&MonitorId::new(name))
        .expect("a row")
}

/// The count of every segment, in `Segment::ALL` order.
fn counts(row: &MonitorStats) -> Vec<u64> {
    Segment::ALL
        .into_iter()
        .map(|segment| row.segment(segment).count())
        .collect()
}

/// One pass of `port` on `DP-1` within `bounds`.
fn pass(pipeline: &mut RenderPipeline, port: &dyn AnyModulePort, bounds: Option<Rect>) {
    let mut fixture = PipelineFixture::<MockLayoutEngine>::default();
    let monitor = MonitorId::new("DP-1");
    let mut ctx = fixture.ctx(&monitor);
    ctx.current_bounds = bounds;
    process_monitor(pipeline, port, ctx);
}

/// One pass of `port` on `DP-1` within `bounds`, laid out by the real engine, which opens popups.
fn pass_with_taffy(pipeline: &mut RenderPipeline, port: &dyn AnyModulePort, bounds: Option<Rect>) {
    let mut fixture = PipelineFixture::<TaffyLayoutAdapter>::default();
    let monitor = MonitorId::new("DP-1");
    let mut ctx = fixture.ctx(&monitor);
    ctx.current_bounds = bounds;
    process_monitor(pipeline, port, ctx);
}

#[test]
fn a_first_pass_without_bounds_counts_every_stage_up_to_layout() {
    let (mut pipeline, stats) = counted();
    pass(&mut pipeline, &TestModulePort::new(text("a")), None);
    let row = row(&stats, "DP-1");
    assert_eq!((row.renders(), row.skipped()), (1, 0));
    // script, diff, layout, layout.styles, layout.tree, layout.floating, paint, paint.bar, paint.floating
    assert_eq!(counts(&row), [1, 1, 1, 1, 1, 0, 0, 0, 0]);
    assert!(row.last_render().is_some());
    assert!(row.last_change().is_some());
}

#[test]
fn an_unchanged_pass_is_skipped_after_the_script_and_the_diff_only() {
    let (mut pipeline, stats) = counted();
    let port = TestModulePort::new(text("a"));
    pass(&mut pipeline, &port, None);
    let first = row(&stats, "DP-1");
    pass(&mut pipeline, &port, None);
    let second = row(&stats, "DP-1");
    assert_eq!((second.renders(), second.skipped()), (2, 1));
    assert_eq!(counts(&second), [2, 2, 1, 1, 1, 0, 0, 0, 0]);
    assert_eq!(second.last_change(), first.last_change());
    assert!(second.last_render() >= first.last_render());
}

#[test]
fn a_pass_with_bounds_counts_the_paint_and_the_bar_paint() {
    let (mut pipeline, stats) = counted();
    pass(
        &mut pipeline,
        &TestModulePort::new(text("a")),
        Some(bounds(20)),
    );
    let row = row(&stats, "DP-1");
    assert_eq!(counts(&row), [1, 1, 1, 1, 1, 0, 1, 1, 0]);
}

#[test]
fn a_pass_with_empty_bounds_paints_nothing_and_counts_no_paint() {
    let (mut pipeline, stats) = counted();
    pass(
        &mut pipeline,
        &TestModulePort::new(text("a")),
        Some(bounds(0)),
    );
    assert_eq!(row(&stats, "DP-1").segment(Segment::Paint).count(), 0);
}

#[test]
fn layout_floating_moves_only_when_floating_content_is_open() {
    let (mut pipeline, stats) = counted();
    pass_with_taffy(
        &mut pipeline,
        &TestModulePort::new(text("a")),
        Some(bounds(20)),
    );
    assert_eq!(
        row(&stats, "DP-1").segment(Segment::LayoutFloating).count(),
        0
    );
    let open = text("b").with_popup(PopupSpec::new(Box::new(text("calendar"))));
    pass_with_taffy(&mut pipeline, &TestModulePort::new(open), Some(bounds(20)));
    let row = row(&stats, "DP-1");
    assert_eq!(row.segment(Segment::LayoutFloating).count(), 1);
    assert_eq!(row.segment(Segment::LayoutTree).count(), 2);
}

#[test]
fn a_skipped_pass_lays_out_and_measures_no_floating_content() {
    let (mut pipeline, stats) = counted();
    let open = text("a").with_popup(PopupSpec::new(Box::new(text("calendar"))));
    let port = TestModulePort::new(open);
    pass_with_taffy(&mut pipeline, &port, Some(bounds(20)));
    assert_eq!(
        row(&stats, "DP-1").segment(Segment::LayoutFloating).count(),
        1
    );
    // Equal tree and bounds: the differ stops it, so nothing is laid out and nothing measured.
    pass_with_taffy(&mut pipeline, &port, Some(bounds(20)));
    let row = row(&stats, "DP-1");
    assert_eq!(row.skipped(), 1);
    assert_eq!(row.segment(Segment::LayoutFloating).count(), 1);
}

/// A layout engine that always fails.
#[derive(Default)]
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

#[test]
fn a_failed_layout_still_counts_the_work_it_did_and_the_pass_is_not_skipped() {
    let (mut pipeline, stats) = counted();
    let mut fixture = PipelineFixture::<FailingEngine>::default();
    let monitor = MonitorId::new("DP-1");
    let mut ctx = fixture.ctx(&monitor);
    ctx.current_bounds = Some(bounds(20));
    let outcome = process_monitor(&mut pipeline, &TestModulePort::new(text("a")), ctx);
    assert!(outcome.is_none());
    let row = row(&stats, "DP-1");
    assert_eq!((row.renders(), row.skipped()), (1, 0));
    assert_eq!(counts(&row), [1, 1, 1, 1, 1, 0, 0, 0, 0]);
    assert!(row.last_change().is_some());
}

#[test]
fn rows_are_per_output_and_an_output_that_comes_back_continues_its_row() {
    let (mut pipeline, stats) = counted();
    let port = TestModulePort::new(text("a"));
    let mut fixture = PipelineFixture::<MockLayoutEngine>::default();
    let (first, second) = (MonitorId::new("DP-1"), MonitorId::new("DP-2"));
    process_monitor(&mut pipeline, &port, fixture.ctx(&first));
    assert!(!stats.snapshot().contains_key(&second));
    process_monitor(&mut pipeline, &port, fixture.ctx(&second));
    assert_eq!(row(&stats, "DP-1").renders(), 1);

    pipeline.retain_monitors(&std::collections::HashSet::from([second]));
    process_monitor(&mut pipeline, &port, fixture.ctx(&first));
    let row = row(&stats, "DP-1");
    assert_eq!((row.renders(), row.skipped()), (2, 0));
}

/// A module whose `render` takes a while.
struct SlowPort(TestModulePort);

impl AnyModulePort for SlowPort {
    fn init(
        &mut self,
        config: &ModuleConfig,
        ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        self.0.init(config, ctx)
    }

    fn subscriptions(&self) -> &[SignalKind] {
        self.0.subscriptions()
    }

    fn styles(&self) -> &[StyleSheetName] {
        self.0.styles()
    }

    fn try_refresh(&mut self, hub: &SignalHub, signals: &[SignalKind]) -> Result<(), ScriptError> {
        self.0.try_refresh(hub, signals)
    }

    fn try_render(&self, ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        std::thread::sleep(Duration::from_millis(5));
        self.0.try_render(ctx)
    }

    fn call_function_with_args(
        &mut self,
        name: &FunctionName,
        args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        self.0.call_function_with_args(name, args)
    }
}

#[test]
fn the_script_total_covers_the_time_render_took() {
    let (mut pipeline, stats) = counted();
    pass(
        &mut pipeline,
        &SlowPort(TestModulePort::new(text("a"))),
        None,
    );
    let row = row(&stats, "DP-1");
    assert!(row.segment(Segment::Script).total() >= Duration::from_millis(5));
    assert!(row.segment(Segment::Script).total() > row.segment(Segment::Diff).total());
    assert!(row.segment(Segment::Script).max() >= Duration::from_millis(5));
}

#[test]
fn a_child_total_lies_inside_its_parent_total() {
    let (mut pipeline, stats) = counted();
    pass(
        &mut pipeline,
        &TestModulePort::new(text("a")),
        Some(bounds(20)),
    );
    let row = row(&stats, "DP-1");
    for child in Segment::ALL {
        let Some(parent) = child.parent() else {
            continue;
        };
        let children: Duration = Segment::ALL
            .into_iter()
            .filter(|segment| segment.parent() == Some(parent))
            .map(|segment| row.segment(segment).total())
            .sum();
        assert!(row.segment(parent).total() >= children, "{}", parent.name());
    }
}

#[test]
fn a_pipeline_made_with_no_entry_counts_into_a_private_one() {
    let mut pipeline = RenderPipeline::new();
    pass(&mut pipeline, &TestModulePort::new(text("a")), None);
    assert_eq!(row(pipeline.stats(), "DP-1").renders(), 1);
}

/// The debug lines of the passes of `port` on `DP-1`, one pass each of `bounds`.
fn debug_lines(port: &TestModulePort, bounds: &[Option<Rect>]) -> Vec<String> {
    let mut pipeline = RenderPipeline::new().with_label(Some("main/clock".to_string()));
    let logs = cranky_test_utils::capture_logs(|| {
        for bounds in bounds {
            pass(&mut pipeline, port, *bounds);
        }
    });
    logs.lines()
        .filter(|line| line.contains("DEBUG"))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_painted_render_logs_one_line_with_four_durations() {
    let lines = debug_lines(&TestModulePort::new(text("a")), &[Some(bounds(20))]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert!(line.contains("rendered"), "{line}");
    assert!(line.contains("module=\"main/clock\""), "{line}");
    assert!(line.contains("monitor=DP-1"), "{line}");
    for stage in ["script_us=", "diff_us=", "layout_us=", "paint_us="] {
        assert!(line.contains(stage), "{stage} in {line}");
    }
}

#[test]
fn a_render_that_painted_nothing_logs_three_durations() {
    let lines = debug_lines(&TestModulePort::new(text("a")), &[None]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("layout_us="), "{}", lines[0]);
    assert!(!lines[0].contains("paint_us="), "{}", lines[0]);
}

#[test]
fn a_skipped_render_logs_one_line_with_two_durations() {
    let lines = debug_lines(&TestModulePort::new(text("a")), &[None, None]);
    assert_eq!(lines.len(), 2, "{lines:?}");
    let line = &lines[1];
    assert!(line.contains("render skipped"), "{line}");
    assert!(
        line.contains("script_us=") && line.contains("diff_us="),
        "{line}"
    );
    assert!(
        !line.contains("layout_us=") && !line.contains("paint_us="),
        "{line}"
    );
}

/// A module whose `render` writes down the stage the stats say it is in.
struct StageProbe {
    stats: Arc<ModuleStats>,
    seen: std::sync::Mutex<Vec<Option<Stage>>>,
}

impl AnyModulePort for StageProbe {
    fn init(
        &mut self,
        _config: &ModuleConfig,
        _ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        Ok(())
    }

    fn subscriptions(&self) -> &[SignalKind] {
        &[]
    }

    fn styles(&self) -> &[StyleSheetName] {
        &[]
    }

    fn try_refresh(
        &mut self,
        _hub: &SignalHub,
        _signals: &[SignalKind],
    ) -> Result<(), ScriptError> {
        Ok(())
    }

    fn try_render(&self, _ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        let stage = self.stats.in_stage().map(|(stage, _)| stage);
        self.seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(stage);
        Ok(text("a"))
    }

    fn call_function_with_args(
        &mut self,
        _name: &FunctionName,
        _args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        Ok(())
    }
}

#[test]
fn the_script_runs_marked_as_in_the_script_stage_and_the_mark_is_gone_after_the_pass() {
    let (mut pipeline, stats) = counted();
    let probe = StageProbe {
        stats: Arc::clone(&stats),
        seen: std::sync::Mutex::default(),
    };

    pass(&mut pipeline, &probe, Some(bounds(100)));

    assert_eq!(*probe.seen.lock().unwrap(), [Some(Stage::Script)]);
    assert!(stats.in_stage().is_none(), "no stage outlives the pass");
}

#[test]
fn a_panicking_script_leaves_no_stage_behind() {
    let (mut pipeline, stats) = counted();
    let port = crate::test_support::PanickingModulePort::new("boom");

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pass(&mut pipeline, &port, Some(bounds(100)));
    }));

    assert!(outcome.is_err());
    assert!(stats.in_stage().is_none());
}

/// A module whose `render` fails while `failing` is set.
struct FlakyPort {
    inner: TestModulePort,
    failing: std::sync::atomic::AtomicBool,
}

impl FlakyPort {
    fn new(node: VNode) -> Self {
        Self {
            inner: TestModulePort::new(node),
            failing: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn fail(&self) {
        self.failing
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl AnyModulePort for FlakyPort {
    fn init(
        &mut self,
        config: &ModuleConfig,
        ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        self.inner.init(config, ctx)
    }

    fn subscriptions(&self) -> &[SignalKind] {
        self.inner.subscriptions()
    }

    fn styles(&self) -> &[StyleSheetName] {
        self.inner.styles()
    }

    fn try_refresh(&mut self, hub: &SignalHub, signals: &[SignalKind]) -> Result<(), ScriptError> {
        self.inner.try_refresh(hub, signals)
    }

    fn try_render(&self, ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        if self.failing.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(ScriptError);
        }
        self.inner.try_render(ctx)
    }

    fn call_function_with_args(
        &mut self,
        name: &FunctionName,
        args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        self.inner.call_function_with_args(name, args)
    }
}

#[test]
fn a_failed_render_keeps_the_last_frame_and_counts_only_the_error() {
    let (mut pipeline, stats) = counted();
    let port = FlakyPort::new(text("a"));
    pass(&mut pipeline, &port, None);
    let before = row(&stats, "DP-1");
    let painted = pipeline.render_trees().clone();
    port.fail();
    pass(&mut pipeline, &port, None);
    let after = row(&stats, "DP-1");
    assert_eq!(after.renders(), before.renders());
    assert_eq!(after.skipped(), before.skipped());
    assert_eq!(counts(&after), counts(&before));
    assert_eq!(pipeline.render_trees().len(), painted.len());
    assert_eq!(
        stats.script_errors(),
        [(crate::domain::stats::ScriptErrorKind::Render, 1)]
    );
}

#[test]
fn a_failed_render_with_no_frame_yet_paints_the_empty_flex_as_a_render() {
    let (mut pipeline, stats) = counted();
    let port = FlakyPort::new(text("a"));
    port.fail();
    pass(&mut pipeline, &port, None);
    let row = row(&stats, "DP-1");
    assert_eq!((row.renders(), row.skipped()), (1, 0));
    assert_eq!(stats.script_errors().len(), 1);
}

#[test]
fn a_render_that_works_again_replaces_the_kept_frame() {
    let (mut pipeline, stats) = counted();
    let port = FlakyPort::new(text("a"));
    pass(&mut pipeline, &port, None);
    port.fail();
    pass(&mut pipeline, &port, None);
    port.failing
        .store(false, std::sync::atomic::Ordering::Relaxed);
    pass(&mut pipeline, &port, Some(bounds(10)));
    assert_eq!(
        row(&stats, "DP-1").renders() + row(&stats, "DP-1").skipped(),
        2
    );
}
