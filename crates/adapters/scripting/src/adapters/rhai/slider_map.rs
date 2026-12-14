//! Lowers the `slider` maps of a Rhai `render()` result into the progress maps the node
//! deserializer reads, so a slider takes the same range fallbacks and snapping as in Lua.
use cranky_primitives::numeric::f64_to_f32;
use cranky_render::vdom::domain::{SliderParams, SliderSpec, UiAction};
use rhai::{Array, Dynamic, Map};

/// The `type` a script gives a slider.
const SLIDER_TYPE: &str = "slider";

/// Rewrites every slider map in `value`, however deep, as a progress map holding the slider.
pub(super) fn lower_sliders(value: &mut Dynamic) {
    if let Some(mut map) = value.write_lock::<Map>() {
        if is_slider(&map) {
            lower_slider(&mut map);
        }
        map.values_mut().for_each(lower_sliders);
        return;
    }
    if let Some(mut items) = value.write_lock::<Array>() {
        items.iter_mut().for_each(lower_sliders);
    }
}

/// Whether `map` is an element of type `slider`.
fn is_slider(map: &Map) -> bool {
    map.get("type")
        .and_then(|kind| kind.clone().into_string().ok())
        .is_some_and(|kind| kind == SLIDER_TYPE)
}

/// The number `value` holds: none for a missing key or `()`, NaN for anything but a number.
fn number_or_nan(value: Option<Dynamic>) -> Option<f32> {
    let value = value?;
    if value.is_unit() {
        return None;
    }
    if let Ok(float) = value.as_float() {
        return Some(f64_to_f32(float));
    }
    let integer = value.as_int().ok().and_then(|int| i32::try_from(int).ok());
    Some(integer.map_or(f32::NAN, |int| f64_to_f32(f64::from(int))))
}

/// Turns the slider `map` into a progress map: the value becomes how far along the range it is,
/// and the range and the `on_change` action go under `slider`.
fn lower_slider(map: &mut Map) {
    let on_change = map.remove("on_change").filter(|action| !action.is_unit());
    let params = SliderParams {
        value: number_or_nan(map.remove("value")),
        min: number_or_nan(map.remove("min")),
        max: number_or_nan(map.remove("max")),
        step: number_or_nan(map.remove("step")),
        on_change: on_change
            .as_ref()
            .and_then(|action| rhai::serde::from_dynamic::<UiAction>(action).ok()),
    };
    let (fraction, spec) = SliderSpec::from_script(params);
    let range = spec.range();
    let mut range_map = Map::new();
    range_map.insert("min".into(), Dynamic::from(f64::from(range.min())));
    range_map.insert("max".into(), Dynamic::from(f64::from(range.max())));
    range_map.insert("step".into(), Dynamic::from(f64::from(range.step())));
    let mut slider = Map::new();
    slider.insert("range".into(), Dynamic::from(range_map));
    if let Some(action) = on_change.filter(|_| spec.on_change().is_some()) {
        slider.insert("on_change".into(), action);
    }
    map.insert("type".into(), Dynamic::from("progress"));
    map.insert("value".into(), Dynamic::from(f64::from(fraction.value())));
    map.insert("slider".into(), Dynamic::from(slider));
}
