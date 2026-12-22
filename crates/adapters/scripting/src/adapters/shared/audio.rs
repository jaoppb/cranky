//! What both engines share of `sys.audio`: the queue its functions fill, and the reading of the
//! target and the numbers a script wrote.
use cranky_events::state::audio::{AudioChange, AudioRequest, AudioTarget};
use cranky_primitives::numeric::f64_to_i64;
use std::sync::{Arc, Mutex};

/// The audio requests a script queued with `sys.audio` and its module has not taken yet.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct AudioOutbox {
    queued: Arc<Mutex<Vec<AudioRequest>>>,
}

/// The device `name` names.
///
/// # Errors
///
/// A message naming what is accepted, for any name but `sink` and `source`.
pub(in crate::adapters) fn target(name: &str) -> Result<AudioTarget, String> {
    match name {
        "sink" => Ok(AudioTarget::Sink),
        "source" => Ok(AudioTarget::Source),
        _ => Err(format!(
            "sys.audio takes \"sink\" or \"source\", not \"{name}\""
        )),
    }
}

/// The change that sets a volume to `percent`, rounded to a whole percentage.
pub(in crate::adapters) fn set_volume(percent: f64) -> AudioChange {
    AudioChange::SetVolume(f64_to_i64(percent.round()))
}

/// The change that moves a volume by `delta` percentage points, rounded to a whole number.
pub(in crate::adapters) fn step_volume(delta: f64) -> AudioChange {
    AudioChange::StepVolume(f64_to_i64(delta.round()))
}

impl AudioOutbox {
    /// Queues `change` for the default device `name` names.
    ///
    /// # Errors
    ///
    /// As [`target`], and then nothing is queued.
    pub(in crate::adapters) fn push(&self, name: &str, change: AudioChange) -> Result<(), String> {
        let request = AudioRequest::new(target(name)?, change);
        self.locked().push(request);
        Ok(())
    }

    /// Hands over what is queued, leaving nothing.
    pub(in crate::adapters) fn take(&self) -> Vec<AudioRequest> {
        std::mem::take(&mut *self.locked())
    }

    /// The queue, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Vec<AudioRequest>> {
        self.queued
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
