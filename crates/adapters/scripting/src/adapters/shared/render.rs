//! What both engines decide the same way when they render a module: the monitor a script is
//! handed and the empty text of a value `ui.text` refuses.
use cranky_primitives::{MonitorId, ScriptMonitorInfo};
use cranky_render::vdom::domain::{
    ElementSelectors, Interactions, TEXT_EXPECTED, TextContent, VNode,
};

/// A text node with no text: what `ui.text` returns for a value it refuses.
pub(in crate::adapters) fn empty_text() -> VNode {
    VNode::new_text(
        TextContent::default(),
        ElementSelectors::default(),
        Interactions::default(),
    )
}

/// The error both engines log for a text value that is neither a string nor a number, `kind`
/// naming what the script gave.
pub(in crate::adapters) fn text_rejected_message(kind: &str) -> String {
    format!("invalid text value: {kind}, expected {TEXT_EXPECTED}")
}

/// The first of `listed` whose id is `monitor`, or a monitor built from the id when the last
/// refresh listed none.
pub(in crate::adapters) fn monitor_for_render(
    listed: impl IntoIterator<Item = ScriptMonitorInfo>,
    monitor: &MonitorId,
) -> ScriptMonitorInfo {
    listed
        .into_iter()
        .find(|info| info.id() == monitor)
        .unwrap_or_else(|| ScriptMonitorInfo::from_id(monitor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monitor_for_render_prefers_the_listed_one_else_derives_from_the_id() {
        let id = MonitorId::new("DP-1");
        let listed = ScriptMonitorInfo::from_id(&id).with_name("listed".into());
        assert_eq!(monitor_for_render([listed], &id).name(), "listed");
        assert_ne!(monitor_for_render([], &id).name(), "listed");
        let other = ScriptMonitorInfo::from_id(&MonitorId::new("DP-2")).with_name("other".into());
        assert_ne!(monitor_for_render([other], &id).name(), "other");
    }
}
