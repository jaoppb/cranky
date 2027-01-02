use super::api::RhaiScript;
use crate::adapters::shared::library::Libraries;
use crate::adapters::shared::subscriptions::{
    SubscriptionSet, dbus_subscription_from, with_default_style,
};
use cranky_config::domain::{BarConfig, ModuleConfig, Remarks};
use cranky_dbus::domain::DBusSubscription;
use cranky_events::signals::SignalKind;
use cranky_module_runtime::ports::ModuleInitError;
use cranky_render::styling::domain::StyleSheetName;
use rhai::Dynamic;

pub(super) fn setup_config_maps(
    script: &mut RhaiScript<'_>,
    config: &ModuleConfig,
    full_config: &cranky_config::domain::Config,
) -> Result<(), ModuleInitError> {
    let root_map = root_config_map(full_config.bars().running());
    let bar_names = bar_names_array(full_config);
    let options_rhai = options_map(script, config)?;
    let shown = full_config.wording().remarks() == Remarks::Shown;

    let scope = script.scope_mut();
    let mut config_map = scope.get_value::<rhai::Map>("config").unwrap_or_default();
    config_map.insert("module".into(), Dynamic::from(options_rhai.clone()));
    config_map.insert("options".into(), Dynamic::from(options_rhai));
    config_map.insert("root".into(), Dynamic::from(root_map));
    config_map.insert("bars".into(), Dynamic::from(bar_names.clone()));
    config_map.insert("surfaces".into(), Dynamic::from(bar_names));
    config_map.insert("remarks".into(), Dynamic::from(shown));

    scope.set_value("config", config_map.clone());

    if let Some(mut cranky_map) = scope.get_value::<rhai::Map>("cranky") {
        cranky_map.insert("config".into(), Dynamic::from(config_map));
        scope.set_value("cranky", cranky_map);
    }

    Ok(())
}

/// The `config.surfaces` array, also read as `config.bars`: the names of the configured bars, sorted.
fn bar_names_array(config: &cranky_config::domain::Config) -> rhai::Array {
    config
        .bars()
        .iter()
        .map(|bar| Dynamic::from(bar.name().as_str().to_string()))
        .collect()
}

/// The `config.root` map: the running bar's script name and height.
fn root_config_map(bar: &BarConfig) -> rhai::Map {
    let mut root_map = rhai::Map::new();
    root_map.insert(
        "name".into(),
        Dynamic::from(bar.module().as_str().to_string()),
    );
    root_map.insert(
        "height".into(),
        Dynamic::from(i64::from(bar.height().value())),
    );
    root_map
}

/// The module's options as the map their JSON parses to.
fn options_map(
    script: &RhaiScript<'_>,
    config: &ModuleConfig,
) -> Result<rhai::Map, ModuleInitError> {
    let options_json = serde_json::to_string(config.options())
        .map_err(|error| ModuleInitError::ConfigError(error.to_string()))?;
    script
        .engine()
        .parse_json(&options_json, true)
        .map_err(|error| ModuleInitError::ScriptError(error.to_string()))
}

/// The field `key` of `map`, if it is a string.
fn string_field(map: &rhai::Map, key: &str) -> Option<String> {
    map.get(key)
        .and_then(|value| value.clone().try_cast::<String>())
}

/// The field `key` of `map`, if it is an array.
fn array_field(map: &rhai::Map, key: &str) -> Option<rhai::Array> {
    map.get(key)
        .and_then(|value| value.clone().try_cast::<rhai::Array>())
}

fn parse_subscriptions_array(subs: &rhai::Array) -> SubscriptionSet {
    let mut set = SubscriptionSet::default();
    for sub in subs {
        if let Some(signal_name) = sub.clone().try_cast::<String>() {
            set.add_named(&signal_name);
        } else if let Some(map) = sub.clone().try_cast::<rhai::Map>()
            && let Some(subscription) = dbus_subscription_from(|key| string_field(&map, key))
        {
            set.add_dbus(subscription);
        }
    }
    set
}

/// The valid style sheet names among the strings of `styles_arr`.
fn parse_styles_array(styles_arr: rhai::Array) -> Vec<StyleSheetName> {
    styles_arr
        .into_iter()
        .filter_map(Dynamic::try_cast::<String>)
        .filter_map(|str_val| StyleSheetName::new(str_val).ok())
        .collect()
}

/// The sheets a library, compiled as `ast`, declares through its `metadata` function.
pub(super) fn declared_styles(engine: &rhai::Engine, ast: &rhai::AST) -> Vec<StyleSheetName> {
    let options = rhai::CallFnOptions::new().eval_ast(false);
    let mut scope = rhai::Scope::new();
    engine
        .call_fn_with_options::<rhai::Map>(options, &mut scope, ast, "metadata", ())
        .ok()
        .and_then(|metadata| array_field(&metadata, "styles"))
        .map_or_default(parse_styles_array)
}

pub(super) fn evaluate_metadata(
    script: &mut RhaiScript<'_>,
    (module_name, libraries): (&str, &Libraries),
) -> (Vec<SignalKind>, Vec<DBusSubscription>, Vec<StyleSheetName>) {
    let mut set = SubscriptionSet::default();
    let mut styles = Vec::new();

    let (engine, scope, ast) = script.parts();
    if let Ok(meta) = engine.call_fn::<rhai::Map>(scope, ast, "metadata", ()) {
        if let Some(subs_arr) = array_field(&meta, "subscriptions") {
            set = parse_subscriptions_array(&subs_arr);
        }
        if let Some(styles_arr) = array_field(&meta, "styles") {
            styles = parse_styles_array(styles_arr);
        }
    } else if let Ok(subs_arr) = engine.call_fn::<rhai::Array>(scope, ast, "subscriptions", ()) {
        set = parse_subscriptions_array(&subs_arr);
    }

    libraries.note(set.deprecated());
    let (subs, dbus_subs) = set.into_parts();
    (subs, dbus_subs, with_default_style(styles, module_name))
}
