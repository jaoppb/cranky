use super::convert::to_lua;
use crate::adapters::shared::library::Libraries;
use crate::adapters::shared::subscriptions::{
    SubscriptionSet, dbus_subscription_from, with_default_style,
};
use cranky_config::domain::{BarConfig, ModuleConfig, Remarks};
use cranky_dbus::domain::DBusSubscription;
use cranky_events::signals::SignalKind;
use cranky_module_runtime::ports::ModuleInitError;
use cranky_render::styling::domain::StyleSheetName;
use mlua::{Function, Lua};

pub(super) fn setup_config_tables(
    lua: &Lua,
    config: &ModuleConfig,
    full_config: &cranky_config::domain::Config,
) -> Result<(), ModuleInitError> {
    let globals = lua.globals();
    let config_table = config_table(lua, &globals).map_err(|error| script_error(&error))?;
    let root_config_table = root_config_table(lua, full_config.bars().running())
        .map_err(|error| script_error(&error))?;
    config_table
        .set("root", root_config_table)
        .map_err(|error| script_error(&error))?;

    set_surface_names(lua, &config_table, full_config).map_err(|error| script_error(&error))?;

    let shown = full_config.wording().remarks() == Remarks::Shown;
    config_table
        .set("remarks", shown)
        .map_err(|error| script_error(&error))?;

    let options_lua = to_lua(lua, config.options()).map_err(|error| {
        ModuleInitError::ConfigError(format!("Failed to convert config to Lua: {error}"))
    })?;
    config_table
        .set("module", options_lua.clone())
        .map_err(|error| script_error(&error))?;
    config_table
        .set("options", options_lua)
        .map_err(|error| script_error(&error))?;

    Ok(())
}

/// A Lua error as the script error a module init reports.
fn script_error(error: &mlua::Error) -> ModuleInitError {
    ModuleInitError::ScriptError(error.to_string())
}

/// The `config` global of the state, created and set when the script has none.
fn config_table(lua: &Lua, globals: &mlua::Table) -> mlua::Result<mlua::Table> {
    if let Some(table) = globals.get::<Option<mlua::Table>>("config")? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    globals.set("config", table.clone())?;
    Ok(table)
}

/// Sets `config.surfaces` of `table`, and `config.bars`, its deprecated spelling.
fn set_surface_names(
    lua: &Lua,
    table: &mlua::Table,
    config: &cranky_config::domain::Config,
) -> mlua::Result<()> {
    let names = bar_names_table(lua, config)?;
    table.set("bars", names.clone())?;
    table.set("surfaces", names)
}

/// The `config.surfaces` list, also read as `config.bars`: the names of the configured bars, sorted.
fn bar_names_table(lua: &Lua, config: &cranky_config::domain::Config) -> mlua::Result<mlua::Table> {
    lua.create_sequence_from(config.bars().iter().map(|bar| bar.name().as_str()))
}

/// The `config.root` table: the running bar's script name and height.
fn root_config_table(lua: &Lua, bar: &BarConfig) -> mlua::Result<mlua::Table> {
    let root_config_table = lua.create_table()?;
    root_config_table.set("name", bar.module().as_str())?;
    root_config_table.set("height", bar.height().value())?;
    Ok(root_config_table)
}

pub(super) fn evaluate_metadata(
    lua: &Lua,
    (module_name, libraries): (&str, &Libraries),
) -> (Vec<SignalKind>, Vec<DBusSubscription>, Vec<StyleSheetName>) {
    let globals = lua.globals();
    let mut set = SubscriptionSet::default();
    let mut styles = Vec::new();

    if let Some(metadata_table) = call_for_table(&globals, "metadata") {
        if let Some(subs_table) = table_field(&metadata_table, "subscriptions") {
            set = parse_subscriptions_table(&subs_table);
        }
        if let Some(styles_table) = table_field(&metadata_table, "styles") {
            styles = parse_styles_table(&styles_table);
        }
    } else if let Some(subscriptions_table) = call_for_table(&globals, "subscriptions") {
        set = parse_subscriptions_table(&subscriptions_table);
    }

    libraries.note(set.deprecated());
    let (subs, dbus_subs) = set.into_parts();
    (subs, dbus_subs, with_default_style(styles, module_name))
}

/// The sheets the table a library returned declares through its `metadata` function.
pub(super) fn declared_styles(library: &mlua::Table) -> Vec<StyleSheetName> {
    call_for_table(library, "metadata")
        .and_then(|metadata| table_field(&metadata, "styles"))
        .map_or_default(|styles| parse_styles_table(&styles))
}

/// The table the function `name` of `table` returns, if there is one and it returns a table.
fn call_for_table(table: &mlua::Table, name: &str) -> Option<mlua::Table> {
    let function = table.get::<Function>(name).ok()?;
    match function.call::<mlua::Value>(()) {
        Ok(mlua::Value::Table(table)) => Some(table),
        _ => None,
    }
}

/// The field `key` of `table`, if it is a table.
fn table_field(table: &mlua::Table, key: &str) -> Option<mlua::Table> {
    match table.get::<mlua::Value>(key) {
        Ok(mlua::Value::Table(field)) => Some(field),
        _ => None,
    }
}

/// The valid style sheet names among the strings of `styles_table`.
fn parse_styles_table(styles_table: &mlua::Table) -> Vec<StyleSheetName> {
    styles_table
        .pairs::<mlua::Value, mlua::Value>()
        .flatten()
        .filter_map(|(_, val)| {
            let mlua::Value::String(lua_string) = val else {
                return None;
            };
            let s_str = lua_string.to_str().ok()?;
            StyleSheetName::new(s_str.as_ref()).ok()
        })
        .collect()
}

fn parse_subscriptions_table(table: &mlua::Table) -> SubscriptionSet {
    let mut set = SubscriptionSet::default();
    for (_, val) in table.pairs::<mlua::Value, mlua::Value>().flatten() {
        match &val {
            mlua::Value::String(lua_string) => {
                set.extend_named(lua_string.to_str().ok().as_deref());
            }
            mlua::Value::Table(dbus_sub) => {
                set.extend_dbus(dbus_subscription_from(|key| string_field(dbus_sub, key)));
            }
            _ => {}
        }
    }
    set
}

/// The field `key` of `table` as a string, if it reads as one.
fn string_field(table: &mlua::Table, key: &str) -> Option<String> {
    table.get::<String>(key).ok()
}
