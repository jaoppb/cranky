//! What a bar answers a command: that it accepted it, or the module instances it runs.
use crate::domain::ClearReport;
use crate::stats::StatsAnswer;
use cranky_events::state::notifications::{DoNotDisturb, NotificationsState};
use serde_json::{Value, json};

/// Whether an instance is the root module of its bar or a module the bar places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleRole {
    /// The module the bar itself runs as.
    Root,
    /// A module the bar's root embeds.
    Placed,
}

/// One running module instance: a module of one bar, as `cranky module instances` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleInstance {
    bar: String,
    variant: String,
    module: String,
    outputs: Vec<String>,
    role: ModuleRole,
}

impl ModuleInstance {
    /// The instance of `module` in `bar`, rendered on no output yet.
    #[must_use]
    pub fn new(bar: impl Into<String>, module: impl Into<String>, role: ModuleRole) -> Self {
        Self {
            bar: bar.into(),
            variant: String::new(),
            module: module.into(),
            outputs: Vec::new(),
            role,
        }
    }

    /// The same instance in the content variant of its bar that `variant` prints as, `[2]` or
    /// `[1,3]`; none for a bar without content rules.
    #[must_use]
    pub fn in_variant(mut self, variant: impl Into<String>) -> Self {
        self.variant = variant.into();
        self
    }

    /// The same instance, rendered on `outputs`.
    #[must_use]
    pub fn rendered_on(mut self, outputs: Vec<String>) -> Self {
        self.outputs = outputs;
        self
    }

    /// The instance's name, `<bar>/<module>` or `<bar>[<rules>]/<module>` in a content variant, as
    /// logs and module errors spell it.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{}{}/{}", self.bar, self.variant, self.module)
    }

    /// The bar the instance belongs to.
    #[must_use]
    pub fn bar(&self) -> &str {
        &self.bar
    }

    /// The module the instance runs.
    #[must_use]
    pub fn module(&self) -> &str {
        &self.module
    }

    /// The outputs the instance renders on.
    #[must_use]
    pub fn outputs(&self) -> &[String] {
        &self.outputs
    }

    /// Whether the instance is its bar's root.
    #[must_use]
    pub const fn role(&self) -> ModuleRole {
        self.role
    }

    /// The instance as the JSON object both the wire and `--json` use.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut object = json!({
            "name": self.name(),
            "surface": self.bar,
            "bar": self.bar,
            "module": self.module,
            "outputs": self.outputs,
            "root": self.role == ModuleRole::Root,
        });
        if let (false, Some(fields)) = (self.variant.is_empty(), object.as_object_mut()) {
            fields.insert("variant".to_owned(), Value::from(self.variant.as_str()));
        }
        object
    }

    /// The instance a JSON object of [`ModuleInstance::to_json`] describes.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key)?.as_str().map(str::to_owned);
        let outputs = value
            .get("outputs")?
            .as_array()?
            .iter()
            .map(|output| output.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?;
        let role = if value.get("root")?.as_bool()? {
            ModuleRole::Root
        } else {
            ModuleRole::Placed
        };
        let variant = text("variant").unwrap_or_default();
        // A bar started before the rename sends only `bar`.
        let surface = text("surface").or_else(|| text("bar"))?;
        let instance = Self::new(surface, text("module")?, role);
        Some(instance.in_variant(variant).rendered_on(outputs))
    }
}

/// What an accepted command comes back with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The bar validated and queued the command; there is nothing to report.
    Done,
    /// The module instances the bar runs.
    Instances(Vec<ModuleInstance>),
    /// The counters of the modules, as `cranky module stats` lists them.
    Stats(StatsAnswer),
    /// Do not disturb as it is after `cranky notifications dnd`.
    Dnd(DoNotDisturb),
    /// The notification list; its `Debug` prints no notification text.
    Notifications(NotificationsState),
    /// What `cranky store clear` did.
    Cleared(ClearReport),
}

impl Answer {
    /// The `data` member of the reply line, when the answer carries data.
    pub(crate) fn data(&self) -> Option<Value> {
        match self {
            Self::Done => None,
            Self::Instances(instances) => {
                let list: Vec<Value> = instances.iter().map(ModuleInstance::to_json).collect();
                Some(json!({ "instances": list }))
            }
            Self::Stats(stats) => Some(json!({ "stats": stats.to_json() })),
            Self::Dnd(dnd) => Some(json!({ "dnd": bool::from(*dnd) })),
            Self::Notifications(state) => Some(json!({ "notifications": state })),
            Self::Cleared(report) => Some(report.data()),
        }
    }

    /// The answer a reply line's `data` describes; `None` when `data` is malformed.
    pub(crate) fn from_data(data: Option<&Value>) -> Option<Self> {
        let Some(data) = data else {
            return Some(Self::Done);
        };
        let Some(list) = data.get("instances") else {
            return Self::from_other_data(data);
        };
        let list = list.as_array()?;
        let instances = list
            .iter()
            .map(ModuleInstance::from_json)
            .collect::<Option<Vec<_>>>()?;
        Some(Self::Instances(instances))
    }

    /// The answer of `data` that lists no instances.
    fn from_other_data(data: &Value) -> Option<Self> {
        if let Some(dnd) = data.get("dnd") {
            return dnd
                .as_bool()
                .map(|active| Self::Dnd(DoNotDisturb::from(active)));
        }
        if let Some(state) = data.get("notifications") {
            let state = serde_json::from_value(state.clone()).ok()?;
            return Some(Self::Notifications(state));
        }
        if data.get("cleared").is_some() {
            return ClearReport::from_data(data).map(Self::Cleared);
        }
        StatsAnswer::from_json(data.get("stats")?).map(Self::Stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(role: ModuleRole) -> ModuleInstance {
        ModuleInstance::new("main", "clock", role).rendered_on(vec!["DP-1".to_owned()])
    }

    #[test]
    fn test_the_name_is_bar_slash_module() {
        assert_eq!(instance(ModuleRole::Placed).name(), "main/clock");
    }

    #[test]
    fn test_a_variant_is_part_of_the_name_and_of_the_json() {
        let ruled = instance(ModuleRole::Placed).in_variant("[1,3]");

        assert_eq!(ruled.name(), "main[1,3]/clock");
        assert_eq!(ruled.bar(), "main");
        assert_eq!(ruled.to_json().get("variant"), Some(&json!("[1,3]")));
        assert_eq!(ModuleInstance::from_json(&ruled.to_json()), Some(ruled));
    }

    #[test]
    fn test_an_instance_round_trips_through_json_with_its_role() {
        for role in [ModuleRole::Root, ModuleRole::Placed] {
            let original = instance(role);
            assert_eq!(
                ModuleInstance::from_json(&original.to_json()),
                Some(original)
            );
        }
    }

    #[test]
    fn test_the_json_has_the_documented_keys() {
        assert_eq!(
            instance(ModuleRole::Root).to_json(),
            json!({"name": "main/clock", "surface": "main", "bar": "main", "module": "clock",
                   "outputs": ["DP-1"], "root": true})
        );
    }

    #[test]
    fn test_an_instance_from_an_older_bar_names_it_only_as_bar() {
        let mut older = instance(ModuleRole::Placed).to_json();
        older.as_object_mut().unwrap().remove("surface");

        assert_eq!(
            ModuleInstance::from_json(&older),
            Some(instance(ModuleRole::Placed))
        );
    }

    #[test]
    fn test_malformed_data_is_no_answer() {
        assert_eq!(Answer::from_data(None), Some(Answer::Done));
        assert_eq!(
            Answer::from_data(Some(&json!({"instances": [{"bar": "x"}]}))),
            None
        );
        assert_eq!(Answer::from_data(Some(&json!({"other": 1}))), None);
    }
}
