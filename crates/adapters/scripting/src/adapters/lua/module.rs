//! The Lua module type and, in tests, a loader for the built-in Lua modules.
use super::api::{
    register_sys_bar, register_sys_brightness, register_sys_metrics, register_sys_mpris,
    register_sys_popup, register_vdom_dsl,
};
use super::api_audio::register_sys_audio;
use super::api_format::register_sys_format;
use super::bar::set_bar;
use super::library::register_libraries;
use crate::adapters::shared::audio::AudioOutbox;
use crate::adapters::shared::bar_command::BarOutbox;
use crate::adapters::shared::brightness::BrightnessOutbox;
use crate::adapters::shared::library::Libraries;
use crate::adapters::shared::mpris::MprisOutbox;
use crate::adapters::shared::popup::PopupState;
use crate::adapters::shared::process_watch::ProcessWatchOutbox;
use crate::adapters::shared::script_time::ScriptTime;
use crate::adapters::shared::wording::ScriptWording;
use cranky_dbus::domain::DBusSubscription;
use cranky_events::signals::SignalKind;
use cranky_module_runtime::ports::BarView;
use mlua::Lua;
use std::sync::Mutex;

/// A module backed by one Lua state, running a script source as an `AnyModulePort`.
///
/// The source runs at `init`, not at construction; the subscriptions and styles its `metadata()`
/// returns are cached then.
#[derive(Debug)]
pub struct LuaModule {
    pub(crate) lua: Mutex<Lua>,
    pub(crate) source: String,
    pub(crate) name: String,
    /// The base bar `bar` describes outside of `render`; set by `init`.
    pub(crate) bar: BarView,
    /// The bar commands `sys.bar` queued and the actor has not taken yet.
    pub(super) bar_outbox: BarOutbox,
    /// The audio requests `sys.audio` queued and the actor has not taken yet.
    pub(super) audio_outbox: AudioOutbox,
    /// The brightness requests `sys.brightness` queued and the actor has not taken yet.
    pub(super) brightness_outbox: BrightnessOutbox,
    /// The `sys.metrics.watch_processes` call the actor has not taken yet.
    pub(super) process_watch: ProcessWatchOutbox,
    /// The controls `sys.mpris` queued and its position watch, which the actor has not taken yet.
    pub(super) mpris: MprisOutbox,
    /// The time `sys.format.time` writes.
    pub(super) time: ScriptTime,
    /// The wording `sys.format.remark` follows.
    pub(super) wording: ScriptWording,
    /// The monitors `sys.popup` has the module's popup open on.
    pub(super) popups: PopupState,
    /// The libraries `require` finds, and the names it was asked for.
    pub(super) libraries: Libraries,
    pub(crate) cached_subs: Vec<SignalKind>,
    pub(crate) cached_dbus_subs: Vec<DBusSubscription>,
    pub(crate) cached_styles: Vec<cranky_render::styling::domain::StyleSheetName>,
}

/// Registers `sys.audio`, `sys.brightness`, `sys.metrics` and `sys.mpris` on `lua`, returning
/// what they fill.
fn register_sys_outboxes(
    lua: &Lua,
) -> (
    AudioOutbox,
    BrightnessOutbox,
    ProcessWatchOutbox,
    MprisOutbox,
) {
    let outboxes = (
        AudioOutbox::default(),
        BrightnessOutbox::default(),
        ProcessWatchOutbox::default(),
        MprisOutbox::default(),
    );
    let _ = register_sys_audio(lua, &outboxes.0);
    let _ = register_sys_brightness(lua, &outboxes.1);
    let _ = register_sys_metrics(lua, &outboxes.2);
    let _ = register_sys_mpris(lua, &outboxes.3);
    outboxes
}

/// Registers `sys.format` and `sys.popup` on `lua`, returning the time, the popup state and the
/// wording they use.
fn register_sys_format_and_popup(lua: &Lua) -> (ScriptTime, PopupState, ScriptWording) {
    let state = (
        ScriptTime::default(),
        PopupState::default(),
        ScriptWording::default(),
    );
    let _ = register_sys_format(lua, &state.0, &state.2);
    let _ = register_sys_popup(lua, &state.1);
    state
}

/// A Lua state with `ui` and `sys` set and `require` finding the libraries of `libraries`.
fn state_with_api(libraries: &Libraries) -> Lua {
    let lua = Lua::new();
    let _ = register_libraries(&lua, libraries);
    let _ = register_vdom_dsl(&lua);
    lua
}

impl LuaModule {
    /// Prepares a Lua state with the module API for `source` without running it, so script errors
    /// surface from `init`. `require` finds no cranky library.
    #[must_use]
    pub fn new(name: String, source: String) -> Self {
        Self::with_libraries(name, source, Libraries::none("lua"))
    }

    /// The same as [`new`](Self::new), with `require` finding the libraries of `libraries`.
    pub(in crate::adapters) fn with_libraries(
        name: String,
        source: String,
        libraries: Libraries,
    ) -> Self {
        let lua = state_with_api(&libraries);
        let bar_outbox = BarOutbox::default();
        let _ = register_sys_bar(&lua, &bar_outbox);
        let (audio_outbox, brightness_outbox, process_watch, mpris) = register_sys_outboxes(&lua);
        let (time, popups, wording) = register_sys_format_and_popup(&lua);
        let bar = BarView::default();
        let _ = set_bar(&lua, &bar);
        Self {
            lua: Mutex::new(lua),
            source,
            name,
            bar,
            bar_outbox,
            audio_outbox,
            brightness_outbox,
            process_watch,
            mpris,
            time,
            wording,
            popups,
            libraries,
            cached_subs: Vec::new(),
            cached_dbus_subs: Vec::new(),
            cached_styles: Vec::new(),
        }
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    struct LuaScriptLoader;

    impl LuaScriptLoader {
        #[must_use]
        fn load_built_in(name: &str) -> Option<String> {
            /// The shipped Lua script `file`, read from the repository's `assets/modules/`.
            macro_rules! script {
                ($file:literal) => {
                    Some(
                        include_str!(concat!(
                            env!("CARGO_MANIFEST_DIR"),
                            "/../../../assets/modules/",
                            $file
                        ))
                        .to_string(),
                    )
                };
            }
            match name {
                "clock" => script!("clock.lua"),
                "calendar" => script!("calendar.lua"),
                "workspace" => script!("workspace.lua"),
                "systray" => script!("systray.lua"),
                "metrics" => script!("metrics.lua"),
                _ => None,
            }
        }
    }

    impl LuaModule {
        #[must_use]
        pub(crate) fn built_in(name: &str) -> Option<Self> {
            let libraries = crate::adapters::test_support::shipped_libraries("lua");
            LuaScriptLoader::load_built_in(name)
                .map(|source| Self::with_libraries(name.to_string(), source, libraries))
        }
    }
}
