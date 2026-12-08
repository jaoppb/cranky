//! Which window sway says has focus, read from its tree.

use crate::support::{Context, Outcome};
use crate::wayland::sway::output_of;
use serde_json::Value;

/// The `app_id` of the focused window, if a window has focus.
pub(crate) async fn focused_app_id() -> Outcome<Option<String>> {
    let reply = output_of("swaymsg", &["-t", "get_tree", "-r"]).await?;
    let tree: Value = serde_json::from_slice(&reply).context("swaymsg JSON")?;
    Ok(focused_in(&tree))
}

/// The `app_id` of the focused node at or under `node`.
fn focused_in(node: &Value) -> Option<String> {
    if node.get("focused").and_then(Value::as_bool) == Some(true) {
        return node.get("app_id")?.as_str().map(str::to_string);
    }
    ["nodes", "floating_nodes"]
        .into_iter()
        .filter_map(|key| node.get(key)?.as_array())
        .flatten()
        .find_map(focused_in)
}
