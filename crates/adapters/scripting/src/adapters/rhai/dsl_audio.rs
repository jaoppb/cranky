//! `sys.audio` for Rhai scripts. `set_volume` and `step_volume` share their names with
//! `sys.mpris`, so `dsl_mpris` registers them and hands the `sys.audio` calls to
//! [`queue_volume`].
use crate::adapters::shared::audio::{AudioOutbox, set_volume, step_volume};
use cranky_events::state::audio::{AudioChange, Mute};
use cranky_events::state::mpris::MprisCommand;
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `sys.audio` map, which tells its calls from those of any other map.
pub(super) const AUDIO_NAMESPACE: &str = "sys.audio";

type Queued = Result<(), Box<EvalAltResult>>;

/// Registers `set_mute(target, muted)` and `toggle_mute(target)` for the `sys.audio` map, which
/// queue the request in `outbox`.
pub(super) fn register_rhai_audio(engine: &mut Engine, outbox: &AudioOutbox) {
    let queue = outbox.clone();
    engine.register_fn(
        "set_mute",
        move |map: rhai::Map, target: &str, muted: bool| -> Queued {
            let change = AudioChange::SetMute(Mute::from(muted));
            push(&map, &queue, (target, change))
        },
    );
    let queue = outbox.clone();
    engine.register_fn(
        "toggle_mute",
        move |map: rhai::Map, target: &str| -> Queued {
            push(&map, &queue, (target, AudioChange::ToggleMute))
        },
    );
}

/// Queues the volume call a script made on `sys.audio`, which arrives as the media player
/// command of the same name, with the target in the player's place.
///
/// # Errors
///
/// For a bad target, and for `seek` and `set_position`, which `sys.audio` does not have.
pub(super) fn queue_volume(
    outbox: &AudioOutbox,
    target: &str,
    command: MprisCommand,
) -> Result<Dynamic, Box<EvalAltResult>> {
    let change = match command {
        MprisCommand::SetVolume(number) => set_volume(number.value()),
        MprisCommand::StepVolume(number) => step_volume(number.value()),
        _ => return Err("sys.audio has no such function".into()),
    };
    outbox.push(target, change)?;
    Ok(Dynamic::UNIT)
}

fn push(map: &rhai::Map, outbox: &AudioOutbox, (target, change): (&str, AudioChange)) -> Queued {
    let namespace = map
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>());
    if namespace.as_deref() != Some(AUDIO_NAMESPACE) {
        return Err("this function is only defined on sys.audio".into());
    }
    Ok(outbox.push(target, change)?)
}
