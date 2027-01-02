//! `sys.time` for Rhai scripts.
use crate::adapters::shared::date::{self, DateArgument, DateField, YearKind};
use crate::adapters::shared::format::FormatValue;
use crate::adapters::shared::script_time::ScriptTime;
use cranky_time::CalendarDate;
use rhai::{Dynamic, Engine, EvalAltResult};

/// The `_ns` of the `sys.time` map, which tells its calls from those of any other map.
pub(super) const TIME_NAMESPACE: &str = "sys.time";

/// What a registered `sys.time` call returns.
type TimeResult<T> = Result<T, Box<EvalAltResult>>;

/// Registers `today`, `date`, `add` and `days_between` for the `sys.time` map, the calendar
/// rules both engines share, reading the time `time` holds.
pub(super) fn register_rhai_time(engine: &mut Engine, time: &ScriptTime) {
    register_today(engine, time);
    register_date(engine, time);
    register_add(engine);
    register_days_between(engine);
}

/// Registers `today`.
fn register_today(engine: &mut Engine, time: &ScriptTime) {
    let time = time.clone();
    engine.register_fn("today", move |target: rhai::Map| -> TimeResult<rhai::Map> {
        check_namespace("today", &target)?;
        Ok(date_map(date::today(&time)))
    });
}

/// Registers `date`.
fn register_date(engine: &mut Engine, time: &ScriptTime) {
    let time = time.clone();
    engine.register_fn(
        "date",
        move |target: rhai::Map, value: Dynamic| -> TimeResult<rhai::Map> {
            check_namespace("date", &target)?;
            date::date(&time, &argument(&value))
                .map(date_map)
                .map_err(|error| error.to_string().into())
        },
    );
}

/// Registers `add`.
fn register_add(engine: &mut Engine) {
    engine.register_fn(
        "add",
        |target: rhai::Map, start: Dynamic, duration: Dynamic| -> TimeResult<rhai::Map> {
            check_namespace("add", &target)?;
            date::add(&argument(&start), &argument(&duration))
                .map(date_map)
                .map_err(|error| error.to_string().into())
        },
    );
}

/// Registers `days_between`.
fn register_days_between(engine: &mut Engine) {
    engine.register_fn(
        "days_between",
        |target: rhai::Map, from: Dynamic, until: Dynamic| -> TimeResult<i64> {
            check_namespace("days_between", &target)?;
            date::days_between(&argument(&from), &argument(&until))
                .map_err(|error| error.to_string().into())
        },
    );
}

/// Fails unless `target` is the `sys.time` map rather than any other map.
fn check_namespace(function: &str, target: &rhai::Map) -> TimeResult<()> {
    let namespace = target
        .get("_ns")
        .and_then(|value| value.clone().try_cast::<String>());
    if namespace.as_deref() == Some(TIME_NAMESPACE) {
        Ok(())
    } else {
        Err(format!("{function} is only defined on sys.time").into())
    }
}

/// The map a script reads `date` from.
fn date_map(date: CalendarDate) -> rhai::Map {
    date::fields(date)
        .into_iter()
        .map(|(name, field)| {
            let held = match field {
                DateField::Number(number) => Dynamic::from(number),
                DateField::Flag(leap) => Dynamic::from(leap == YearKind::Leap),
            };
            (name.into(), held)
        })
        .collect()
}

/// `value` as `sys.time` reads it. A key holding `()` is left out, as Lua leaves out one holding
/// `nil`.
fn argument(value: &Dynamic) -> DateArgument {
    let Some(map) = value.read_lock::<rhai::Map>() else {
        return DateArgument::Value(scalar(value));
    };
    DateArgument::Fields(
        map.iter()
            .filter(|(_, held)| !held.is_unit())
            .map(|(key, held)| (key.to_string(), scalar(held)))
            .collect(),
    )
}

fn scalar(value: &Dynamic) -> FormatValue {
    if value.is_unit() {
        FormatValue::Absent
    } else if let Ok(whole) = value.as_int() {
        FormatValue::Whole(whole)
    } else if let Ok(fraction) = value.as_float() {
        FormatValue::Fraction(fraction)
    } else if let Ok(text) = value.clone().into_string() {
        FormatValue::Text(text)
    } else {
        FormatValue::Other
    }
}
