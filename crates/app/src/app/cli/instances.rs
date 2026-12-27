//! `module instances`: the module instances a running bar reports, as a table or as JSON.

use super::inspect::{Format, table};
use cranky_control::instances::{ModuleInstance, ModuleRole};
use serde_json::{Value, json};

/// `instances` as `format` says: a table `NAME SURFACE MODULE OUTPUTS ROOT`, or the JSON object
/// `{"instances": [...]}` whose keys are stable.
pub(in crate::app) fn render(instances: &[ModuleInstance], format: Format) -> String {
    match format {
        Format::Json => {
            let list: Vec<Value> = instances.iter().map(ModuleInstance::to_json).collect();
            format!("{}\n", json!({ "instances": list }))
        }
        Format::Text => {
            let head = ["NAME", "SURFACE", "MODULE", "OUTPUTS", "ROOT"].map(str::to_owned);
            let rows: Vec<Vec<String>> = std::iter::once(head.to_vec())
                .chain(instances.iter().map(cells))
                .collect();
            table(&rows)
        }
    }
}

/// The table cells of one instance; no outputs read `-`.
fn cells(instance: &ModuleInstance) -> Vec<String> {
    let outputs = if instance.outputs().is_empty() {
        "-".to_owned()
    } else {
        instance.outputs().join(",")
    };
    let root = match instance.role() {
        ModuleRole::Root => "yes",
        ModuleRole::Placed => "no",
    };
    vec![
        instance.name(),
        instance.bar().to_owned(),
        instance.module().to_owned(),
        outputs,
        root.to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<ModuleInstance> {
        let outputs = ["DP-1", "HDMI-A-1"].map(str::to_owned).to_vec();
        vec![
            ModuleInstance::new("main", "bar", ModuleRole::Root).rendered_on(outputs),
            ModuleInstance::new("side", "clock", ModuleRole::Placed),
        ]
    }

    #[test]
    fn test_the_text_table_lists_name_bar_module_outputs_and_root() {
        let expected = [
            "NAME        SURFACE  MODULE  OUTPUTS        ROOT",
            "main/bar    main     bar     DP-1,HDMI-A-1  yes",
            "side/clock  side     clock   -              no",
            "",
        ];

        assert_eq!(render(&sample(), Format::Text), expected.join("\n"));
    }

    #[test]
    fn test_the_json_lists_every_instance_under_instances() {
        let value: Value = serde_json::from_str(&render(&sample(), Format::Json)).unwrap();

        assert_eq!(
            value,
            json!({"instances": [
                {"name": "main/bar", "surface": "main", "bar": "main", "module": "bar",
                 "outputs": ["DP-1", "HDMI-A-1"], "root": true},
                {"name": "side/clock", "surface": "side", "bar": "side", "module": "clock",
                 "outputs": [], "root": false},
            ]})
        );
    }

    #[test]
    fn test_no_instances_is_an_empty_list_and_a_header() {
        assert_eq!(render(&[], Format::Json), "{\"instances\":[]}\n");
        assert_eq!(
            render(&[], Format::Text),
            "NAME  SURFACE  MODULE  OUTPUTS  ROOT\n"
        );
    }
}
