//! `signals.audio`, read from a Lua and from a Rhai script.
use crate::adapters::{LuaEngineAdapter, RhaiEngineAdapter};
use crate::ports::ScriptEnginePort;
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::audio::{AudioDevice, AudioState, Mute};
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNodeKind;

/// A script of each engine that shows what it reads of the default devices.
const LUA_AUDIO: &str = r#"
    function metadata() return { subscriptions = { "audio" }, styles = {} } end
    function refresh() end
    function render(monitor)
        local audio = signals.audio
        local sink = audio.sink
        return ui.text({ text = table.concat({
            tostring(audio.available), sink.name, sink.description, tostring(sink.volume),
            tostring(sink.muted), tostring(audio.source == nil) }, " ") })
    end
"#;
const RHAI_AUDIO: &str = r#"
    fn metadata() { #{ subscriptions: ["audio"], styles: [] } }
    fn refresh() {}
    fn render(monitor) {
        let audio = signals.audio;
        let sink = audio.sink;
        ui.text(#{ text: audio.available.to_string() + " " + sink.name + " " + sink.description
            + " " + sink.volume.to_string() + " " + sink.muted.to_string()
            + " " + (audio.source == ()).to_string() })
    }
"#;

/// The module `engine` loads from `source`, initialized.
fn audio_module(engine: &dyn ScriptEnginePort, source: &str) -> Box<dyn AnyModulePort> {
    let mut module = engine.load_module("audio", source).unwrap();
    let config = ModuleConfig::new(ModuleName::new("audio"), ModuleOptions::default());
    let full = Config::default();
    module
        .init(&config, &InitContext::new(&full, &BarView::default()))
        .unwrap();
    module
}

/// What the module shows after `Audio` changed on a hub with a sink and no source.
fn audio_shown(engine: &dyn ScriptEnginePort, source: &str) -> String {
    let sink = AudioDevice::new(("alsa".into(), "Speakers".into()), 130, Mute::Muted);
    let hub = SignalHub::new(Config::default());
    hub.audio_tx()
        .send(AudioState::connected(Some(sink), None))
        .unwrap();
    let mut module = audio_module(engine, source);
    module.refresh(&hub, &[SignalKind::Audio]);
    match module.render_on(&MonitorId::new("DP-1")).kind() {
        VNodeKind::Text { text } => text.as_str().to_string(),
        other => panic!("a text: {other:?}"),
    }
}

#[test]
fn test_both_engines_read_the_same_audio_signal() {
    let expected = "true alsa Speakers 130 true true";
    assert_eq!(
        audio_shown(&LuaEngineAdapter::default(), LUA_AUDIO),
        expected
    );
    assert_eq!(
        audio_shown(&RhaiEngineAdapter::default(), RHAI_AUDIO),
        expected
    );
}

#[test]
fn test_audio_in_metadata_subscribes_both_engines_to_the_signal() {
    let engines: [(&dyn ScriptEnginePort, &str); 2] = [
        (&LuaEngineAdapter::default(), LUA_AUDIO),
        (&RhaiEngineAdapter::default(), RHAI_AUDIO),
    ];
    for (engine, source) in engines {
        let module = audio_module(engine, source);
        assert_eq!(module.subscriptions(), [SignalKind::Audio]);
    }
}
