//! The JSON of the stats types: what the wire and `--json` both carry.
//!
//! The decoder ignores keys it does not know, reads a missing counter as 0 and a missing map as
//! empty, and gives `None` for a value of the wrong type.
use super::{ModuleEntry, ModuleState, MonitorRow, MonitorState, StageStats, StatsAnswer};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The state of a module whose entry has none.
const UNKNOWN_STATE: &str = "unknown";

/// The counter `key` of `object`: 0 when missing, `None` when it is not an integer.
fn counter(object: &Map<String, Value>, key: &str) -> Option<u64> {
    object.get(key).map_or(Some(0), Value::as_u64)
}

/// A value of the wrong type.
struct WrongType;

/// The optional integer `key` of `object`: `None` when missing, an error when it is not an
/// integer.
fn optional(object: &Map<String, Value>, key: &str) -> Result<Option<u64>, WrongType> {
    object
        .get(key)
        .map_or(Ok(None), |found| found.as_u64().map(Some).ok_or(WrongType))
}

/// The object `key` of `object` read entry by entry: empty when missing, `None` when it is not an
/// object or an entry does not read.
fn entries<T>(
    object: &Map<String, Value>,
    key: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<BTreeMap<String, T>> {
    let Some(found) = object.get(key) else {
        return Some(BTreeMap::new());
    };
    found
        .as_object()?
        .iter()
        .map(|(name, value)| Some((name.clone(), read(value)?)))
        .collect()
}

impl StageStats {
    /// The stage as the JSON object the wire carries.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({ "count": self.count, "total_us": self.total_us, "max_us": self.max_us })
    }

    /// The stage a JSON object of [`StageStats::to_json`] describes.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        Some(Self::new(
            counter(object, "count")?,
            counter(object, "total_us")?,
            counter(object, "max_us")?,
        ))
    }
}

impl MonitorRow {
    /// The row as the JSON object the wire carries.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let stages: Map<String, Value> = self
            .stages
            .iter()
            .map(|(name, stage)| (name.clone(), stage.to_json()))
            .collect();
        let mut row = Map::new();
        row.insert("renders".to_owned(), json!(self.renders));
        row.insert("skipped".to_owned(), json!(self.skipped));
        row.insert("stages".to_owned(), Value::Object(stages));
        row.extend(self.optional_members());
        Value::Object(row)
    }

    /// The members of the row that are left out when they have no value.
    fn optional_members(&self) -> impl Iterator<Item = (String, Value)> {
        [
            ("state", self.state.written().map(Value::from)),
            (
                "last_render_age_ms",
                self.last_render_age_ms.map(Value::from),
            ),
            (
                "last_change_age_ms",
                self.last_change_age_ms.map(Value::from),
            ),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key.to_owned(), value?)))
    }

    /// The row a JSON object of [`MonitorRow::to_json`] describes.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let state = match object.get("state") {
            None => MonitorState::Connected,
            Some(text) => MonitorState::from_text(text.as_str()?),
        };
        let mut row = Self::new(counter(object, "renders")?, counter(object, "skipped")?)
            .with_state(state)
            .with_ages(
                optional(object, "last_render_age_ms").ok()?,
                optional(object, "last_change_age_ms").ok()?,
            );
        row.stages = entries(object, "stages", StageStats::from_json)?;
        Some(row)
    }
}

impl ModuleEntry {
    /// The entry as the JSON object the wire carries.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let monitors: Map<String, Value> = self
            .monitors
            .iter()
            .map(|(output, row)| (output.clone(), row.to_json()))
            .collect();
        let mut entry = json!({
            "module": self.module,
            "state": self.state.as_str(),
            "since_ms": self.since_ms,
            "refreshes": self.refreshes,
            "script_errors": self.script_errors,
            "monitors": monitors,
        });
        if let (Some(stage), Some(age), Some(object)) =
            (self.stage(), self.stage_age_ms(), entry.as_object_mut())
        {
            object.insert("stage".to_owned(), json!(stage));
            object.insert("stage_age_ms".to_owned(), json!(age));
        }
        entry
    }

    /// The entry a JSON object of [`ModuleEntry::to_json`] describes; only `module` is needed.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let state = match object.get("state") {
            None => ModuleState::Other(UNKNOWN_STATE.to_owned()),
            Some(text) => ModuleState::from_text(text.as_str()?),
        };
        let mut entry = Self::new(object.get("module")?.as_str()?, state)
            .with_since_ms(counter(object, "since_ms")?);
        entry.refreshes = entries(object, "refreshes", Value::as_u64)?;
        entry.script_errors = entries(object, "script_errors", Value::as_u64)?;
        entry.monitors = entries(object, "monitors", MonitorRow::from_json)?;
        if let Some(stage) = object.get("stage").and_then(Value::as_str) {
            entry = entry.with_stage(stage, counter(object, "stage_age_ms")?);
        }
        Some(entry)
    }
}

impl StatsAnswer {
    /// The answer as the JSON object `{"modules": [...]}`, which sits under `data.stats` and
    /// under `stats` of `--json`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let modules: Vec<Value> = self.modules.iter().map(ModuleEntry::to_json).collect();
        json!({ "modules": modules })
    }

    /// The answer a JSON object of [`StatsAnswer::to_json`] describes.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let modules = value
            .get("modules")?
            .as_array()?
            .iter()
            .map(ModuleEntry::from_json)
            .collect::<Option<Vec<_>>>()?;
        Some(Self::new(modules))
    }
}
