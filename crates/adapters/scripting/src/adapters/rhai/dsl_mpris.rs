//! `ui.action.mpris` for Rhai scripts: click actions that ask a media player over D-Bus to play,
//! pause or change track, never through a shell.
use cranky_events::state::mpris::{MprisCommand, MprisControl, PlayerName};
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `ui.action.mpris` map, which tells its calls from those of any other map.
pub(super) const MPRIS_NAMESPACE: &str = "ui.action.mpris";

/// The `ui.action.mpris` verbs and the command each one sends.
const VERBS: [(&str, MprisCommand); 6] = [
    ("play_pause", MprisCommand::PlayPause),
    ("next", MprisCommand::Next),
    ("previous", MprisCommand::Previous),
    ("play", MprisCommand::Play),
    ("pause", MprisCommand::Pause),
    ("stop", MprisCommand::Stop),
];

/// Registers `play_pause`, `next`, `previous`, `play`, `pause` and `stop`, each taking the player,
/// for the `ui.action.mpris` map.
pub(super) fn register_rhai_mpris(engine: &mut Engine) {
    for (name, command) in VERBS {
        engine.register_fn(
            name,
            move |target: rhai::Map, player: String| -> Result<Dynamic, Box<EvalAltResult>> {
                action(
                    &target,
                    &MprisControl::new(PlayerName::new(player), command),
                )
            },
        );
    }
}

/// The action sending `control`, when `target` is the `ui.action.mpris` map.
fn action(target: &rhai::Map, control: &MprisControl) -> Result<Dynamic, Box<EvalAltResult>> {
    let is_mpris = target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
        .as_deref()
        == Some(MPRIS_NAMESPACE);
    if !is_mpris {
        return Err("this function is only defined on ui.action.mpris".into());
    }
    let mut action = rhai::Map::new();
    action.insert("Mpris".into(), rhai::serde::to_dynamic(control)?);
    Ok(Dynamic::from(action))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `script` evaluates to with the mpris functions registered and `mpris` bound to a map
    /// whose `_ns` is `namespace`.
    fn eval(namespace: &str, script: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let mut engine = Engine::new();
        register_rhai_mpris(&mut engine);
        let mut map = rhai::Map::new();
        map.insert("_ns".into(), Dynamic::from(namespace.to_string()));
        let mut scope = rhai::Scope::new();
        scope.push("mpris", map);
        engine.eval_with_scope(&mut scope, script)
    }

    #[test]
    fn the_functions_are_refused_on_any_other_map() {
        for verb in VERBS.map(|(name, _)| name) {
            let error = eval("sys", &format!(r#"mpris.{verb}("spotify")"#)).unwrap_err();
            assert!(
                error.to_string().contains("ui.action.mpris"),
                "{verb}: {error}"
            );
        }
    }

    #[test]
    fn the_functions_build_the_action_on_the_mpris_map() {
        let built = eval(MPRIS_NAMESPACE, r#"mpris.next("spotify")"#).unwrap();
        let map = built.try_cast::<rhai::Map>().unwrap();
        assert!(map.contains_key("Mpris"));
    }
}
