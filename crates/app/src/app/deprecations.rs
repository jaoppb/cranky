//! What a loaded module uses that a later release stops reading, said the same way by the bar's
//! log and by `config check`.
use cranky_config::domain::ModuleConfig;
use cranky_module_runtime::ports::{AnyModulePort, DeprecatedName};
use cranky_primitives::ModuleName;

/// The module whose `bar` option is named `surface` now.
const DRAWER_TOGGLE: &str = "drawer_toggle";

/// The sentence saying which deprecated names `module`, loaded as `config` says, uses: those of
/// its script and libraries, and the `bar` option of `drawer_toggle`; `None` when it uses none.
pub(in crate::app) fn deprecation_of(
    module: &dyn AnyModulePort,
    config: &ModuleConfig,
) -> Option<String> {
    let mut names = module.deprecated_names();
    names.extend(old_option(config));
    (!names.is_empty()).then(|| sentence(config.name(), &names))
}

fn old_option(config: &ModuleConfig) -> Option<DeprecatedName> {
    let old = config.name().as_str() == DRAWER_TOGGLE && config.options().get("bar").is_some();
    old.then_some(DeprecatedName::DrawerOption)
}

fn sentence(name: &ModuleName, names: &[DeprecatedName]) -> String {
    format!(
        "module `{}` {}",
        name.as_str(),
        DeprecatedName::sentence(names)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_module_runtime::test_support::RecordingModulePort;
    use cranky_primitives::{DynamicValue, ModuleOptions};
    use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};
    use std::collections::HashMap;

    fn said(name: &str, option: Option<&str>) -> Option<String> {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let module = RecordingModulePort::new(rect, Vec::new());
        let options = option
            .map(|key| (key.to_owned(), DynamicValue::String("drawer".to_owned())))
            .into_iter()
            .collect::<HashMap<_, _>>();
        let config = ModuleConfig::new(name.into(), ModuleOptions::new(options));
        deprecation_of(&module, &config)
    }

    #[test]
    fn test_only_the_bar_option_of_drawer_toggle_is_deprecated() {
        assert_eq!(
            said("drawer_toggle", Some("bar")).unwrap(),
            "module `drawer_toggle` uses `options.bar`, deprecated and gone in v0.26.0: \
             use `options.surface`"
        );
        assert_eq!(said("drawer_toggle", Some("surface")), None);
        assert_eq!(said("drawer_toggle", None), None);
        assert_eq!(said("clock", Some("bar")), None);
    }
}
