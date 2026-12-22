//! `ui.action.mpris` and `sys.mpris` for Rhai scripts: click actions and script calls that ask a
//! media player over D-Bus to play, pause, change track, seek or set the volume, never through a
//! shell.
use super::dsl_audio::{AUDIO_NAMESPACE, queue_volume};
use crate::adapters::shared::audio::AudioOutbox;
use crate::adapters::shared::mpris::{MprisOutbox, VALUE_VERBS, ValueVerb};
use cranky_events::state::mpris::{MprisCommand, MprisControl, MprisNumber, PlayerName};
use cranky_primitives::numeric::i64_to_f64;
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `ui.action.mpris` map, which tells its calls from those of any other map.
pub(super) const MPRIS_NAMESPACE: &str = "ui.action.mpris";

/// The `_ns` of the `sys.mpris` map.
pub(super) const SYS_MPRIS_NAMESPACE: &str = "sys.mpris";

/// The `ui.action.mpris` verbs without a number and the command each one sends.
const VERBS: [(&str, MprisCommand); 6] = [
    ("play_pause", MprisCommand::PlayPause),
    ("next", MprisCommand::Next),
    ("previous", MprisCommand::Previous),
    ("play", MprisCommand::Play),
    ("pause", MprisCommand::Pause),
    ("stop", MprisCommand::Stop),
];

type Built = Result<Dynamic, Box<EvalAltResult>>;

/// Registers the verbs of `ui.action.mpris`, which build a click action, and of `sys.mpris`,
/// which queue the control in `outbox` for the module to hand on. Rhai picks a function by name
/// and argument types, so each verb is registered once and branches on the `_ns` of its map;
/// `set_volume` and `step_volume` also serve `sys.audio`, which queues in `audio`.
pub(super) fn register_rhai_mpris(
    engine: &mut Engine,
    (outbox, audio): (&MprisOutbox, &AudioOutbox),
) {
    for (name, command) in VERBS {
        engine.register_fn(name, move |target: rhai::Map, player: String| -> Built {
            action(
                &target,
                &MprisControl::new(PlayerName::new(player), command),
            )
        });
    }
    for verb in VALUE_VERBS {
        register_valued(engine, (outbox, audio), verb);
    }
    let record = outbox.clone();
    engine.register_fn(
        "watch_position",
        move |target: rhai::Map, watching: bool| -> Result<(), Box<EvalAltResult>> {
            if namespace(&target).as_deref() != Some(SYS_MPRIS_NAMESPACE) {
                return Err("watch_position is only defined on sys.mpris".into());
            }
            record.watch(watching.into());
            Ok(())
        },
    );
}

/// Registers a verb with a number, for a fractional and for a whole one.
fn register_valued(
    engine: &mut Engine,
    (outbox, audio): (&MprisOutbox, &AudioOutbox),
    (name, command): ValueVerb,
) {
    let fractional = (outbox.clone(), audio.clone());
    engine.register_fn(
        name,
        move |target: rhai::Map, player: String, value: f64| -> Built {
            let number = MprisNumber::new(value);
            valued(&target, &fractional, (player, command(number)))
        },
    );
    let whole = (outbox.clone(), audio.clone());
    engine.register_fn(
        name,
        move |target: rhai::Map, player: String, value: i64| -> Built {
            let number = MprisNumber::new(i64_to_f64(value));
            valued(&target, &whole, (player, command(number)))
        },
    );
}

/// The `_ns` of `target`, if it has one.
fn namespace(target: &rhai::Map) -> Option<String> {
    target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>())
}

/// The action sending `control`, when `target` is the `ui.action.mpris` map.
fn action(target: &rhai::Map, control: &MprisControl) -> Built {
    if namespace(target).as_deref() != Some(MPRIS_NAMESPACE) {
        return Err("this function is only defined on ui.action.mpris".into());
    }
    let mut action = rhai::Map::new();
    action.insert("Mpris".into(), rhai::serde::to_dynamic(control)?);
    Ok(Dynamic::from(action))
}

/// What a verb with a number does: build the action on `ui.action.mpris`, queue the control in
/// `outbox` on `sys.mpris` or the volume change in `audio` on `sys.audio` (both returning `()`),
/// and fail anywhere else.
fn valued(
    target: &rhai::Map,
    (outbox, audio): &(MprisOutbox, AudioOutbox),
    request: (String, MprisCommand),
) -> Built {
    let (player, command) = request;
    match namespace(target).as_deref() {
        Some(AUDIO_NAMESPACE) => queue_volume(audio, &player, command),
        Some(SYS_MPRIS_NAMESPACE) => {
            outbox.push(player, command);
            Ok(Dynamic::UNIT)
        }
        _ => action(target, &MprisControl::new(PlayerName::new(player), command)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `script` evaluates to with the mpris functions registered and `mpris` bound to a map
    /// whose `_ns` is `namespace`.
    fn eval(namespace: &str, outbox: &MprisOutbox, script: &str) -> Built {
        let mut engine = Engine::new();
        register_rhai_mpris(&mut engine, (outbox, &AudioOutbox::default()));
        let mut map = rhai::Map::new();
        map.insert("_ns".into(), Dynamic::from(namespace.to_string()));
        let mut scope = rhai::Scope::new();
        scope.push("mpris", map);
        engine.eval_with_scope(&mut scope, script)
    }

    #[test]
    fn the_plain_functions_are_refused_on_any_other_map() {
        for verb in VERBS.map(|(name, _)| name) {
            let outbox = MprisOutbox::default();
            let error = eval("sys", &outbox, &format!(r#"mpris.{verb}("spotify")"#)).unwrap_err();
            assert!(
                error.to_string().contains("ui.action.mpris"),
                "{verb}: {error}"
            );
        }
    }

    #[test]
    fn the_functions_with_a_number_are_refused_on_any_other_map() {
        for verb in VALUE_VERBS.map(|(name, _)| name) {
            let outbox = MprisOutbox::default();
            let error =
                eval("sys", &outbox, &format!(r#"mpris.{verb}("spotify", 1.5)"#)).unwrap_err();
            assert!(
                error.to_string().contains("ui.action.mpris"),
                "{verb}: {error}"
            );
            assert_eq!(outbox.take_controls().len(), 0);
        }
        let outbox = MprisOutbox::default();
        let error = eval("ui.action.mpris", &outbox, "mpris.watch_position(true)").unwrap_err();
        assert!(error.to_string().contains("sys.mpris"), "{error}");
        assert_eq!(outbox.take_watch(), None);
    }

    #[test]
    fn the_functions_build_the_action_on_the_mpris_map() {
        let outbox = MprisOutbox::default();
        let built = eval(MPRIS_NAMESPACE, &outbox, r#"mpris.next("spotify")"#).unwrap();
        assert!(built.try_cast::<rhai::Map>().unwrap().contains_key("Mpris"));
        let built = eval(MPRIS_NAMESPACE, &outbox, r#"mpris.seek("spotify", 10)"#).unwrap();
        assert!(built.try_cast::<rhai::Map>().unwrap().contains_key("Mpris"));
        assert_eq!(outbox.take_controls().len(), 0);
    }

    #[test]
    fn on_the_sys_map_the_functions_queue_the_control_and_return_unit() {
        let outbox = MprisOutbox::default();
        let built = eval(
            SYS_MPRIS_NAMESPACE,
            &outbox,
            r#"mpris.set_volume("spotify", 0.5)"#,
        );
        assert!(built.unwrap().is_unit());
        let controls = outbox.take_controls();
        let expected = MprisControl::new(
            PlayerName::new("spotify"),
            MprisCommand::SetVolume(MprisNumber::new(0.5)),
        );
        assert_eq!(controls, [expected]);
        let watched = eval(SYS_MPRIS_NAMESPACE, &outbox, "mpris.watch_position(true)");
        assert!(watched.unwrap().is_unit());
        assert!(outbox.take_watch().is_some());
    }
}
