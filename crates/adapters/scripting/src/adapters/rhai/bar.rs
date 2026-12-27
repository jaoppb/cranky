//! The `bar` global of a Rhai module: the bar the module sits in, as a plain map.
use cranky_module_runtime::ports::BarView;
use rhai::{Dynamic, Map, Scope};

/// The map a script sees as `bar`: `name`, `edge` (`()` at the centre), `orientation` and
/// `size` of `bar`.
pub(super) fn bar_map(bar: &BarView) -> Map {
    let mut map = Map::new();
    map.insert(
        "name".into(),
        Dynamic::from(bar.name().as_str().to_string()),
    );
    map.insert(
        "edge".into(),
        bar.edge().map_or(Dynamic::UNIT, |edge| {
            Dynamic::from(edge.as_str().to_string())
        }),
    );
    map.insert(
        "orientation".into(),
        Dynamic::from(bar.orientation().as_str().to_string()),
    );
    map.insert("size".into(), Dynamic::from(i64::from(bar.size())));
    map
}

/// Sets the `bar` variable of `scope` to the map of `bar`, adding it when the scope has none.
pub(super) fn set_bar(scope: &mut Scope<'static>, bar: &BarView) {
    scope.set_or_push("bar", bar_map(bar));
}
