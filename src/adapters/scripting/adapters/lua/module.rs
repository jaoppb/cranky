//! The Lua module type and, in tests, a loader for the built-in Lua widgets.
use super::api::register_vdom_dsl;
use crate::shared::dbus::domain::DBusSubscription;
use crate::shared::events::signals::SignalKind;
use mlua::Lua;
use std::sync::Mutex;

#[cfg(test)]
pub(crate) struct LuaScriptLoader;

#[cfg(test)]
impl LuaScriptLoader {
    #[must_use]
    pub(crate) fn load_built_in(name: &str) -> Option<String> {
        /// The shipped Lua script `file`, read from the repository's `assets/widgets/`.
        macro_rules! script {
            ($file:literal) => {
                Some(
                    include_str!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/assets/widgets/",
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

/// A module backed by one Lua state, running a script source as an `AnyModulePort`.
///
/// The source runs at `init`, not at construction; the subscriptions and styles its `metadata()`
/// returns are cached then.
#[derive(Debug)]
pub struct LuaModule {
    pub(crate) lua: Mutex<Lua>,
    pub(crate) source: String,
    pub(crate) name: String,
    pub(crate) cached_subs: Vec<SignalKind>,
    pub(crate) cached_dbus_subs: Vec<DBusSubscription>,
    pub(crate) cached_styles: Vec<crate::features::render::styling::domain::StyleSheetName>,
}

impl LuaModule {
    /// Prepares a Lua state with the module API for `source` without running it, so script errors
    /// surface from `init`.
    #[must_use]
    pub fn new(name: String, source: String) -> Self {
        let lua = Lua::new();
        let _ = register_vdom_dsl(&lua);
        Self {
            lua: Mutex::new(lua),
            source,
            name,
            cached_subs: Vec::new(),
            cached_dbus_subs: Vec::new(),
            cached_styles: Vec::new(),
        }
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn built_in(name: &str) -> Option<Self> {
        LuaScriptLoader::load_built_in(name).map(|source| Self::new(name.to_string(), source))
    }
}
