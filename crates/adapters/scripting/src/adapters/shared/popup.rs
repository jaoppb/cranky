//! What both engines share of `sys.popup`: the monitors a module shows its popup on.
use cranky_module_runtime::ports::{POPUP_DISMISS_FUNCTION, ScriptArgs};
use cranky_primitives::FunctionName;
use cranky_render::vdom::domain::ScriptValue;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// The monitors, by id, a module's script has its popup open on.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct PopupState {
    open: Arc<Mutex<BTreeSet<String>>>,
}

impl PopupState {
    /// Opens the popup on `monitor` when it is closed there, and closes it when it is open.
    pub(in crate::adapters) fn toggle(&self, monitor: &str) {
        let mut open = self.locked();
        if !open.remove(monitor) {
            open.insert(monitor.to_owned());
        }
    }

    /// Closes the popup on `monitor`; nothing happens when it is already closed.
    pub(in crate::adapters) fn close(&self, monitor: &str) {
        self.locked().remove(monitor);
    }

    /// Whether the popup is open on `monitor`.
    pub(in crate::adapters) fn is_open(&self, monitor: &str) -> bool {
        self.locked().contains(monitor)
    }

    /// Whether the popup is open on any monitor.
    pub(in crate::adapters) fn any_open(&self) -> bool {
        !self.locked().is_empty()
    }

    /// Closes the popup on the monitor of `args` when `name` is the runtime's popup dismissal, so
    /// a script need not define `on_popup_dismiss` to keep the state right.
    pub(in crate::adapters) fn close_on_dismissal(&self, name: &FunctionName, args: &ScriptArgs) {
        if name.as_str() != POPUP_DISMISS_FUNCTION {
            return;
        }
        let Some(ScriptValue::Text(monitor)) = args.ctx().get("monitor") else {
            return;
        };
        self.close(monitor);
    }

    /// The set, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.open
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The error both engines raise for a `sys.popup` argument that is no monitor, `function` naming
/// the call.
pub(in crate::adapters) fn monitor_rejected_message(function: &str) -> String {
    format!("sys.popup.{function}: expected a monitor or its id")
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_module_runtime::ports::ScriptCtx;
    use cranky_primitives::MonitorId;

    fn dismissal(function: &str, ctx: &ScriptCtx) -> (FunctionName, ScriptArgs) {
        (
            FunctionName::new(function),
            ScriptArgs::new(ctx.clone(), &[]),
        )
    }

    #[test]
    fn test_a_toggle_opens_then_closes_one_monitor_and_leaves_the_others() {
        let state = PopupState::default();
        state.toggle("DP-1");
        assert!(state.is_open("DP-1"));
        assert!(!state.is_open("DP-2"));
        assert!(state.any_open());
        state.toggle("DP-1");
        assert!(!state.is_open("DP-1"));
        assert!(!state.any_open());
    }

    #[test]
    fn test_close_is_harmless_on_a_closed_monitor() {
        let state = PopupState::default();
        state.close("DP-1");
        assert!(!state.any_open());
        state.toggle("DP-2");
        state.close("DP-1");
        assert!(state.is_open("DP-2"));
    }

    #[test]
    fn test_a_popup_dismissal_closes_its_monitor_and_no_other_call_does() {
        let state = PopupState::default();
        state.toggle("DP-1");
        state.toggle("DP-2");
        let dp1 = ScriptCtx::dismiss(&MonitorId::new("DP-1"));
        let dp2 = ScriptCtx::dismiss(&MonitorId::new("DP-2"));
        let (name, args) = dismissal("on_popup_dismiss", &dp1);
        state.close_on_dismissal(&name, &args);
        assert!(!state.is_open("DP-1"));
        assert!(state.is_open("DP-2"));

        let (name, args) = dismissal("on_panel_dismiss", &dp2);
        state.close_on_dismissal(&name, &args);
        let click = ScriptCtx::click(Some(&MonitorId::new("DP-2")));
        let (name, args) = dismissal("toggle_popup", &click);
        state.close_on_dismissal(&name, &args);
        let (name, args) = dismissal("on_popup_dismiss", &ScriptCtx::click(None));
        state.close_on_dismissal(&name, &args);
        assert!(state.is_open("DP-2"));
    }
}
