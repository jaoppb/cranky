//! What the app reads from a script that shows a surface as it renders new content: its command,
//! then the size of what it rendered, then its answer, in Lua and Rhai alike.

use cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::SignalHub;
use cranky_module_runtime::application::{ModuleActor, ModuleContext};
use cranky_module_runtime::domain::RenderServices;
use cranky_module_runtime::ports::{
    AnyModulePort, BarView, InitContext, LayoutEvent, LayoutEventSender, ModuleHandles,
    ModuleSenders,
};
use cranky_module_runtime::test_support::MockSurfaceManager;
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_primitives::{
    ChildBounds, ModuleId, ModuleName, ModuleOptions, MonitorId, SizeConstraint,
};
use cranky_render::layout_engine::domain::{DisplayCommand, DisplayCommandSender};
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::vdom::adapters::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::{UiCommand, UiCommandSender};
use cranky_scripting::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use cranky_scripting::ports::ScriptEnginePort;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

const LUA: &str = r#"
    local count = 0
    function refresh()
        count = count + 1
        sys.surface("show", "quick")
    end
    function render(monitor) return ui.text(string.rep("w", count)) end
"#;

const RHAI: &str = r#"
    let count = 0;
    fn refresh() {
        count += 1;
        sys.surface("show", "quick");
    }
    fn render(monitor) {
        let text = "";
        for index in 0..count { text += "w"; }
        ui.text(text)
    }
"#;

type Log = Arc<Mutex<Vec<&'static str>>>;

fn module_of(engine: &dyn ScriptEnginePort, source: &str) -> Box<dyn AnyModulePort> {
    let mut module = engine.load_module("order", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("order"), ModuleOptions::default());
    let full = Config::default();
    module
        .init(&config, &InitContext::new(&full, &BarView::default()))
        .unwrap();
    module
}

/// Waits until `log` holds an answer.
async fn answered(log: &Log) {
    while !log.lock().unwrap().contains(&"answer") {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn hub_with_dp1() -> Arc<SignalHub> {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let scales = HashMap::from([(MonitorId::new("DP-1"), Scale::new(1.0))]);
    hub.monitor_scales_tx().send_replace(scales);
    hub
}

/// Senders that write to `log` what goes to the app, in order.
fn recording_senders(
    log: &Log,
) -> ModuleSenders<
    impl LayoutEventSender + use<>,
    impl DisplayCommandSender + use<>,
    impl UiCommandSender + use<>,
> {
    let (layout_log, ui_log) = (log.clone(), log.clone());
    ModuleSenders::new(
        Arc::new(move |event: LayoutEvent| layout_log.lock().unwrap().push(name_of(&event))),
        Arc::new(|_: DisplayCommand| {}),
        Arc::new(move |_: UiCommand| ui_log.lock().unwrap().push("show")),
    )
}

const fn name_of(event: &LayoutEvent) -> &'static str {
    match event {
        LayoutEvent::ModuleSizeChanged { .. } => "size",
        LayoutEvent::Rendered { .. } => "answer",
        LayoutEvent::ContainerLayoutsCalculated { .. } => "children",
    }
}

fn services() -> RenderServices<TinySkiaCanvasFactory> {
    RenderServices::new(
        TinySkiaCanvasFactory::new(),
        Arc::new(CompositeStyleResolver::new(vec![])),
        Arc::new(DefaultVdomDiffAdapter::new()),
    )
}

/// What an actor running `module` sends once it has started, then is given new bounds and asked
/// to render and answer.
async fn sent_by(module: Box<dyn AnyModulePort>) -> Vec<&'static str> {
    let log = Log::default();
    let senders = recording_senders(&log);
    let handles = ModuleHandles::new(hub_with_dp1(), Arc::new(MockSurfaceManager), senders);
    let (layouts, layout_rx) = watch::channel(HashMap::new());
    let (requests, requests_rx) = watch::channel(0);
    let ctx = ModuleContext::new(ModuleId::new(1), handles, layout_rx).with_requests(requests_rx);
    let task = ModuleActor::new(module, ctx, services()).spawn();
    tokio::time::sleep(Duration::from_millis(100)).await;
    log.lock().unwrap().clear();
    let rect = Rect::new(Position::new(0, 0), Size::new(200, 30));
    let bounds = ChildBounds::new(rect, SizeConstraint::none());
    layouts.send_replace(HashMap::from([(MonitorId::new("DP-1"), bounds)]));
    requests.send_replace(1);
    answered(&log).await;
    task.abort();
    log.lock().unwrap().clone()
}

#[test]
fn both_engines_send_the_show_then_the_size_then_the_answer() {
    cranky_test_utils::block_on(async {
        let modules = [
            module_of(&LuaEngineAdapter::default(), LUA),
            module_of(&RhaiEngineAdapter::default(), RHAI),
        ];
        for module in modules {
            assert_eq!(sent_by(module).await, ["show", "size", "answer"]);
        }
    });
}
