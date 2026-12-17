//! `sys.mpris` leaves the same controls, in the same order, and the same position watch, whether
//! a Lua or a Rhai script calls it.
use cranky_config::domain::{Config, ModuleConfig};
use cranky_events::signals::PositionWatch;
use cranky_events::state::mpris::{MprisCommand, MprisControl, MprisNumber, PlayerName};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{FunctionName, ModuleOptions};

/// What each engine holds after its `call` function ran the `lua` and the `rhai` body: the
/// controls and the position watch.
type Left = (Vec<MprisControl>, Option<PositionWatch>);

fn left_after(lua: &str, rhai: &str) -> [Left; 2] {
    let (mut lua_module, mut rhai_module) = initialised(lua, rhai);
    let send = FunctionName::new("send");
    lua_module.call_function(&send).unwrap();
    rhai_module.call_function(&send).unwrap();
    [
        (
            lua_module.take_mpris_controls(),
            lua_module.take_position_watch(),
        ),
        (
            rhai_module.take_mpris_controls(),
            rhai_module.take_position_watch(),
        ),
    ]
}

/// A Lua and a Rhai module whose `send` function runs the `lua` and the `rhai` body.
fn initialised(
    lua: &str,
    rhai: &str,
) -> (
    crate::adapters::lua::LuaModule,
    crate::adapters::rhai::RhaiModule,
) {
    let mut lua_module = crate::adapters::lua::LuaModule::new(
        "mpris".into(),
        format!("function send() {lua} end function render(monitor) end"),
    );
    let mut rhai_module = crate::adapters::rhai::RhaiModule::new(
        "mpris".into(),
        &format!("fn send(ctx) {{ {rhai} }} fn render(monitor) {{ }}"),
    )
    .unwrap();
    let config = ModuleConfig::new("mpris".into(), ModuleOptions::default());
    lua_module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    rhai_module
        .init_in_main_bar(&config, &Config::default())
        .unwrap();
    (lua_module, rhai_module)
}

fn control(command: MprisCommand) -> MprisControl {
    MprisControl::new(PlayerName::new("spotify"), command)
}

#[test]
fn both_engines_queue_each_verb_in_order_and_hand_them_over_once() {
    let [from_lua, from_rhai] = left_after(
        r#"sys.mpris.seek("spotify", -10) sys.mpris.set_position("spotify", 75.5)
           sys.mpris.set_volume("spotify", 0.4) sys.mpris.step_volume("spotify", 0.05)"#,
        r#"sys.mpris.seek("spotify", -10); sys.mpris.set_position("spotify", 75.5);
           sys.mpris.set_volume("spotify", 0.4); sys.mpris.step_volume("spotify", 0.05);"#,
    );
    let number = MprisNumber::new;
    let expected = vec![
        control(MprisCommand::Seek(number(-10.0))),
        control(MprisCommand::SetPosition(number(75.5))),
        control(MprisCommand::SetVolume(number(0.4))),
        control(MprisCommand::StepVolume(number(0.05))),
    ];
    assert_eq!(from_lua, (expected.clone(), None));
    assert_eq!(from_rhai, (expected, None));
}

#[test]
fn both_engines_record_the_latest_position_watch() {
    let [from_lua, from_rhai] = left_after(
        "sys.mpris.watch_position(true) sys.mpris.watch_position(false)",
        "sys.mpris.watch_position(true); sys.mpris.watch_position(false);",
    );
    assert_eq!(from_lua, (Vec::new(), Some(PositionWatch::Stop)));
    assert_eq!(from_rhai, (Vec::new(), Some(PositionWatch::Stop)));
    let [from_lua, from_rhai] = left_after(
        "sys.mpris.watch_position(true)",
        "sys.mpris.watch_position(true);",
    );
    assert_eq!(from_lua.1, Some(PositionWatch::Start));
    assert_eq!(from_rhai.1, Some(PositionWatch::Start));
}

#[test]
fn a_script_that_never_calls_it_leaves_nothing() {
    assert_eq!(left_after("", ""), [(Vec::new(), None), (Vec::new(), None)]);
}
