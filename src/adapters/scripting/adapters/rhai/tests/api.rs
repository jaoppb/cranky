#[cfg(test)]
mod tests {
    use crate::adapters::scripting::adapters::rhai::RhaiModule;
    use crate::features::module_runtime::ports::AnyModulePort;
    use crate::features::render::vdom::domain::UiAction;
    use crate::shared::events::core::PointerButton;
    use crate::shared::events::state::systray::{SystrayActionName, SystrayId};
    use crate::shared::primitives::{MonitorId, ScriptMonitorInfo};

    const NAMESPACES_SOURCE: &str = r#"
        fn init() {
            // cranky namespaces
            assert(cranky != ());
            assert(cranky.ui != ());
            assert(cranky.signals != ());
            assert(cranky.config != ());
            assert(cranky.sys != ());

            // aliases
            assert(ui != ());
            assert(signals != ());
            assert(config != ());
            assert(sys != ());
        }
        fn refresh() {}
        fn render(monitor) {
            let txt = ui.text("Namespace Test", "title");
            let btn = ui.element.text("Element Alias");
            return ui.flex([txt, btn]);
        }
    "#;

    #[test]
    fn test_rhai_cranky_namespaces_and_aliases() {
        let mut module = RhaiModule::new("test_ns".into(), NAMESPACES_SOURCE).unwrap();
        let mod_config = crate::shared::config::domain::ModuleConfig::new(
            "test_ns".into(),
            crate::shared::primitives::ModuleOptions::default(),
        );
        let config = crate::shared::config::domain::Config::default();
        assert!(module.init(&mod_config, &config).is_ok());
        let node = module.render(&MonitorId::new("DP-1"));
        assert_eq!(
            node.tag(),
            crate::features::render::vdom::domain::NodeTag::Flex
        );
        assert_eq!(node.children().len(), 2);
    }

    const UI_ACTIONS_SOURCE: &str = r#"
        fn init() {}
        fn refresh() {}
        fn render(monitor) {
            let a1 = ui.action.exec("echo test");
            let a2 = ui.action.script_call("toggle_popup");
            let a3 = ui.action.systray(42, "Activate");

            return ui.flex(#{
                children: [
                    ui.text(#{ text: "Click", on_click: a1 }),
                    ui.text(#{ text: "Call", on_click: a2 }),
                    ui.text(#{ text: "Systray", on_click: a3 })
                ]
            });
        }
    "#;

    #[test]
    fn test_rhai_ui_actions() {
        let module = RhaiModule::new("test_actions".into(), UI_ACTIONS_SOURCE).unwrap();
        let node = module.render(&MonitorId::new("DP-1"));
        assert_eq!(node.children().len(), 3);

        let click1 = node.children()[0].on_click().unwrap();
        assert_eq!(
            click1.get(PointerButton::Left),
            Some(&UiAction::Exec("echo test".into()))
        );

        let click2 = node.children()[1].on_click().unwrap();
        assert_eq!(
            click2.get(PointerButton::Left),
            Some(&UiAction::ScriptCall(
                crate::shared::primitives::FunctionName::new("toggle_popup")
            ))
        );

        let click3 = node.children()[2].on_click().unwrap();
        assert_eq!(
            click3.get(PointerButton::Left),
            Some(&UiAction::SystrayAction {
                id: SystrayId::new("42"),
                action: SystrayActionName::parse_str("Activate"),
                pos: None
            })
        );
    }

    const RICH_MONITOR_SOURCE: &str = r#"
        fn init() {}
        fn refresh() {}
        fn render(monitor) {
            if monitor.id == "DP-2" {
                assert(monitor.is_focused == false);
                return ui.text("unfocused");
            }

            // Assert monitor properties
            assert(monitor.id == "DP-1");
            assert(monitor.name == "DP-1");
            assert(monitor.width == 1920);
            assert(monitor.height == 1080);
            assert(monitor.scale == 1.5);
            assert(monitor.is_focused == true);
            assert(monitor.active_workspace_id == 1);
            assert(monitor.special_workspace_id == 2);
            assert(to_string(monitor) == "DP-1");

            // Assert sys
            assert(sys.hostname() != "");
            sys.log.info("Rendering on monitor " + monitor.name);

            let cur = sys.monitors.current(monitor);
            assert(cur.id == monitor.id);

            return ui.text("Mon: " + monitor.name);
        }
    "#;

    #[test]
    fn test_rhai_rich_monitor_and_sys() {
        let mut module = RhaiModule::new("test_sys".into(), RICH_MONITOR_SOURCE).unwrap();
        let test_mon = ScriptMonitorInfo::from_id(&MonitorId::new("DP-1"))
            .with_name("DP-1".to_string())
            .with_size(crate::shared::primitives::geometry::Size::new(1920, 1080))
            .with_scale(crate::shared::primitives::geometry::Scale::new(1.5))
            .with_focused(crate::shared::primitives::MonitorFocus::Focused)
            .with_workspaces(
                Some(1),
                Some(crate::shared::primitives::ScriptWorkspaceId::Number(2)),
            );
        let unfocused = ScriptMonitorInfo::from_id(&MonitorId::new("DP-2"));
        module.cached_monitors = vec![test_mon, unfocused];

        let node = module.render(&MonitorId::new("DP-1"));
        assert_eq!(
            node.tag(),
            crate::features::render::vdom::domain::NodeTag::Text
        );
        // A failed assert renders an empty flex instead of the text.
        let node = module.render(&MonitorId::new("DP-2"));
        assert_eq!(
            node.tag(),
            crate::features::render::vdom::domain::NodeTag::Text
        );
    }

    #[test]
    fn test_rhai_render_grid() {
        let source = r#"
        fn init() {}
        fn refresh() {}
        fn render(monitor) {
            return ui.grid([
                ui.text("Grid item 1"),
                ui.text("Grid item 2")
            ]);
        }
    "#;
        let module = RhaiModule::new("test_grid".into(), source).unwrap();
        let render_node = module.render(&MonitorId::new("DP-1"));
        assert_eq!(
            render_node.tag(),
            crate::features::render::vdom::domain::NodeTag::Grid
        );
        assert_eq!(render_node.children().len(), 2);
    }

    const POPUP_AND_PANEL_SOURCE: &str = r#"
        fn init() {}
        fn refresh() {}
        fn render(monitor) {
            let p_content = ui.text("Popup content");
            let pop = ui.popup(#{
                content: p_content,
                anchor: "bottom",
                offset: [5, 10],
            });

            let panel_content = ui.text("Panel content");
            let pan = ui.panel(#{
                content: panel_content,
                layer: "overlay",
                anchor: ["top", "right"],
                margin: #{ top: 15, right: 25 },
                exclusive_zone: 0,
                keyboard: "none",
            });

            return ui.rect(#{
                popup: pop,
                panel: pan,
            });
        }
    "#;

    #[test]
    fn test_rhai_vnode_with_popup_and_panel() {
        let module = RhaiModule::new("test_pop_pan".into(), POPUP_AND_PANEL_SOURCE).unwrap();
        let node = module.render(&MonitorId::new("DP-1"));
        assert!(node.popup().is_some());
        let popup = node.popup().unwrap();
        assert_eq!(
            popup.anchor_direction(),
            crate::features::render::vdom::domain::AnchorDirection::Bottom
        );
        let offset = popup.offset().unwrap();
        assert_eq!((offset.dx(), offset.dy()), (5, 10));

        assert!(node.panel().is_some());
        let panel = node.panel().unwrap();
        assert_eq!(
            panel.layer(),
            crate::features::render::vdom::domain::PanelLayer::Overlay
        );
        let anchor = panel.anchor();
        assert_eq!(
            (anchor.top(), anchor.right(), anchor.bottom()),
            (true, true, false)
        );
        let margin = panel.margin();
        assert_eq!((margin.top().value(), margin.right().value()), (15, 25));
    }

    #[test]
    fn test_rhai_vnode_with_popup_default_offset_none() {
        let source = r#"
        fn init() {}
        fn refresh() {}
        fn render(monitor) {
            let p_content = ui.text("Popup content");
            let pop = ui.popup(#{
                content: p_content,
                anchor: "bottom",
            });
            return ui.rect(#{
                popup: pop,
            });
        }
    "#;
        let module = RhaiModule::new("test_pop_none".into(), source).unwrap();
        let node = module.render(&MonitorId::new("DP-1"));
        assert!(node.popup().is_some());
        let popup = node.popup().unwrap();
        assert_eq!(popup.offset(), None);
    }
    #[test]
    fn test_rhai_vnode_key_is_reconciliation_identity() {
        // `key` reaches `VNode` with zero Rust-side parsing: `ui.flex`/`ui.grid`
        // pass an arbitrary props map straight through (see dsl_elements.rs),
        // and `VNode` deserializes `key` like any other field. This test is the
        // guard against that assumption silently breaking.
        let source = r#"
        fn init() {}
        fn refresh() {}
        fn render(monitor) {
            return ui.flex(#{
                key: "ws-3",
                id: "ws-3",
                children: [],
            });
        }
    "#;
        let module = RhaiModule::new("test_key".into(), source).unwrap();
        let node = module.render(&MonitorId::new("DP-1"));
        assert_eq!(
            node.key()
                .map(crate::features::render::vdom::domain::NodeKey::as_str),
            Some("ws-3")
        );
        assert_eq!(
            node.element_id()
                .map(crate::features::render::styling::domain::ElementId::as_str),
            Some("ws-3")
        );
    }

    #[test]
    fn test_rhai_vnode_without_key_has_none() {
        let source = r#"
        fn init() {}
        fn refresh() {}
        fn render(monitor) {
            return ui.rect("box");
        }
    "#;
        let module = RhaiModule::new("test_no_key".into(), source).unwrap();
        let node = module.render(&MonitorId::new("DP-1"));
        assert_eq!(node.key(), None);
    }
}
