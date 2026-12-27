//! The `surface` global of a Rhai module, the surface the module sits in as a plain map, and
//! `bar`, its deprecated spelling.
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

/// The map a script sees as `surface`: `name`, `anchor`, `orientation`, and the `width` and
/// `height` it has on screen, `()` while unknown.
fn surface_map(bar: &BarView) -> Map {
    let pixels =
        |side: Option<u32>| side.map_or(Dynamic::UNIT, |side| Dynamic::from(i64::from(side)));
    let text = |value: &str| Dynamic::from(value.to_string());
    Map::from([
        ("name".into(), text(bar.name().as_str())),
        ("anchor".into(), text(bar.anchor().as_str())),
        ("orientation".into(), text(bar.orientation().as_str())),
        ("width".into(), pixels(bar.on_screen().width())),
        ("height".into(), pixels(bar.on_screen().height())),
    ])
}

/// Sets the `surface` and `bar` variables of `scope` to the maps of `bar`, adding each when the
/// scope has none.
pub(super) fn set_bar(scope: &mut Scope<'static>, bar: &BarView) {
    scope.set_or_push("surface", surface_map(bar));
    scope.set_or_push("bar", bar_map(bar));
}
