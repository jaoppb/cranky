//! `ui.action.surface` and `sys.surface` for Rhai scripts, also named `bar`.
use crate::adapters::shared::bar_command::{BarOutbox, MonitorOption, command_from};
use cranky_render::vdom::domain::BarCommand;
use rhai::{Dynamic, Engine, EvalAltResult};

/// Registers `surface(verb, name)` and `surface(verb, name, opts)`, also named `bar`: on
/// `ui.action` it builds the action showing, hiding or toggling the surface, and on `sys` it
/// queues that command in `outbox`.
pub(super) fn register_rhai_bar(engine: &mut Engine, outbox: &BarOutbox) {
    for name in ["surface", "bar"] {
        register_named(engine, name, outbox);
    }
}

/// [`register_rhai_bar`] under the one name `function`.
fn register_named(engine: &mut Engine, function: &str, outbox: &BarOutbox) {
    let queue = outbox.clone();
    engine.register_fn(
        function,
        move |target: rhai::Map, verb: String, name: String| {
            bar_call(&queue, &target, (&verb, name, None))
        },
    );
    let queue = outbox.clone();
    engine.register_fn(
        function,
        move |target: rhai::Map, verb: String, name: String, opts: rhai::Map| {
            bar_call(&queue, &target, (&verb, name, Some(&opts)))
        },
    );
}

/// The action on `ui.action`, and unit after queuing the command on any other target.
fn bar_call(
    outbox: &BarOutbox,
    target: &rhai::Map,
    (verb, name, opts): (&str, String, Option<&rhai::Map>),
) -> Result<Dynamic, Box<EvalAltResult>> {
    let command = command(verb, name, opts)?;
    if !is_action_namespace(target) {
        outbox.push(command);
        return Ok(Dynamic::UNIT);
    }
    let mut action = rhai::Map::new();
    action.insert("Bar".into(), rhai::serde::to_dynamic(&command)?);
    Ok(Dynamic::from(action))
}

/// Whether `target` is the `ui.action` map rather than `sys`.
fn is_action_namespace(target: &rhai::Map) -> bool {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some("ui.action")
}

/// The command `verb`, `name` and the `monitor` of `opts` spell, or a script error.
fn command(
    verb: &str,
    name: String,
    opts: Option<&rhai::Map>,
) -> Result<BarCommand, Box<EvalAltResult>> {
    let monitor = opts.map(monitor_option).transpose()?.flatten();
    command_from(verb, name, monitor).map_err(|message| {
        EvalAltResult::ErrorRuntime(Dynamic::from(message), rhai::Position::NONE).into()
    })
}

/// The `monitor` an `opts` map holds: a string, or an array of strings.
fn monitor_option(opts: &rhai::Map) -> Result<Option<MonitorOption>, Box<EvalAltResult>> {
    let Some(value) = opts.get("monitor") else {
        return Ok(None);
    };
    if let Some(name) = value.clone().try_cast::<String>() {
        return Ok(Some(MonitorOption::One(name)));
    }
    let names: Option<Vec<String>> = value
        .clone()
        .try_cast::<rhai::Array>()
        .and_then(|list| list.into_iter().map(Dynamic::try_cast).collect());
    names.map(MonitorOption::Many).map(Some).ok_or_else(|| {
        EvalAltResult::ErrorRuntime(
            Dynamic::from("opts.monitor must be an output name, \"all\" or a list of output names"),
            rhai::Position::NONE,
        )
        .into()
    })
}
