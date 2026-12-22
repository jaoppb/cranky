//! `sys.audio` queues the same requests, and fails on the same calls, from a Lua and from a Rhai
//! script.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::state::audio::{AudioChange, AudioRequest, AudioTarget, Mute};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions};

/// A Lua and a Rhai module whose `queue` function runs the `lua` and the `rhai` body.
fn modules(lua: &str, rhai: &str) -> [Box<dyn AnyModulePort>; 2] {
    let lua_module = crate::adapters::lua::LuaModule::new(
        "audio".into(),
        format!("function queue() {lua} end function render(monitor) end"),
    );
    let rhai_module = crate::adapters::rhai::RhaiModule::new(
        "audio".into(),
        &format!("fn queue(ctx) {{ {rhai} }} fn render(monitor) {{ }}"),
    )
    .unwrap();
    let mut modules: [Box<dyn AnyModulePort>; 2] = [Box::new(lua_module), Box::new(rhai_module)];
    let config = ModuleConfig::new("audio".into(), ModuleOptions::default());
    for module in &mut modules {
        module
            .init_in_main_bar(&config, &Config::default())
            .unwrap();
    }
    modules
}

fn queued(lua: &str, rhai: &str) -> [Vec<AudioRequest>; 2] {
    modules(lua, rhai).map(|mut module| {
        module.call_function(&FunctionName::new("queue")).unwrap();
        module.take_audio_requests()
    })
}

#[test]
fn test_both_engines_queue_the_same_audio_requests() {
    let [from_lua, from_rhai] = queued(
        r#"sys.audio.set_volume("sink", 40.6) sys.audio.step_volume("source", -5) sys.audio.set_mute("sink", true) sys.audio.set_mute("source", false) sys.audio.toggle_mute("source")"#,
        r#"sys.audio.set_volume("sink", 40.6); sys.audio.step_volume("source", -5); sys.audio.set_mute("sink", true); sys.audio.set_mute("source", false); sys.audio.toggle_mute("source");"#,
    );
    let (sink, source) = (AudioTarget::Sink, AudioTarget::Source);
    let expected = [
        AudioRequest::new(sink, AudioChange::SetVolume(41)),
        AudioRequest::new(source, AudioChange::StepVolume(-5)),
        AudioRequest::new(sink, AudioChange::SetMute(Mute::Muted)),
        AudioRequest::new(source, AudioChange::SetMute(Mute::Unmuted)),
        AudioRequest::new(source, AudioChange::ToggleMute),
    ];
    assert_eq!(from_lua, expected);
    assert_eq!(from_rhai, expected);
}

/// Calls that name no device, or pass something that is not the type the function takes.
const BAD_CALLS: [&str; 7] = [
    r#"sys.audio.set_volume("speakers", 10)"#,
    r#"sys.audio.toggle_mute("speakers")"#,
    r#"sys.audio.set_volume("sink", "10")"#,
    r#"sys.audio.step_volume("sink", true)"#,
    r#"sys.audio.set_mute("sink", 1)"#,
    r#"sys.audio.set_mute("speakers", true)"#,
    r"sys.audio.step_volume(1, 1)",
];

#[test]
fn test_a_bad_target_or_value_is_a_script_error_in_both_engines() {
    for call in BAD_CALLS {
        for mut module in modules(call, call) {
            let result = module.call_function(&FunctionName::new("queue"));
            assert!(result.is_err(), "{call}");
            assert_eq!(module.take_audio_requests(), Vec::new(), "{call}");
        }
    }
}
