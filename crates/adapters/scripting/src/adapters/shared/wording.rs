//! What both engines share of `sys.format.remark`: the wording of the configuration a module was
//! given, and the error of a wrong argument.
use cranky_config::domain::Wording;
use std::sync::{Arc, Mutex};

/// The error of a `sys.format.remark` whose fact is not a string.
pub(in crate::adapters) const NOT_A_FACT: &str = "sys.format.remark: expected fact to be a string";

/// The error of a `sys.format.remark` whose remark is neither a string nor a list of them.
pub(in crate::adapters) const NOT_A_REMARK: &str =
    "sys.format.remark: expected remark to be a string or a list of strings";

/// The wording `sys.format.remark` follows: that of the configuration the module was initialised
/// with.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct ScriptWording {
    current: Arc<Mutex<Wording>>,
}

impl ScriptWording {
    /// Follows `wording` from now on.
    pub(in crate::adapters) fn set(&self, wording: Wording) {
        *self.locked() = wording;
    }

    /// `fact`, with a remark of `remarks` when remarks are shown.
    pub(in crate::adapters) fn say(&self, fact: &str, remarks: &[String]) -> String {
        self.locked().say(fact, remarks)
    }

    /// The slot, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Wording> {
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
