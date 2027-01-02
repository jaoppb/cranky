//! What `sys.store` is to a module of either engine: whose data it reaches, when it is opened and
//! where it can be called, and what it leaves of Rhai's own maps.
use super::store_test_support::{
    BOTH, Case, Language, assert_message, click, map, owner, run, text,
};
use crate::adapters::test_support::hub_with_monitors;
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::signals::SignalKind;
use cranky_module_runtime::ports::RenderContext;
use cranky_primitives::MonitorId;
use cranky_store::adapters::FileStore;
use cranky_store::adapters::MemoryStore;
use cranky_store::domain::ListError;
use cranky_store::domain::OwnerName;
use cranky_store::domain::Value;
use cranky_store::ports::OwnerStore;
use cranky_store::ports::Store;
use cranky_test_utils::TestHome;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

const WRITER: Case = Case {
    lua: r#"function init() sys.store.set("k", 7) end"#,
    rhai: r#"fn init() { sys.store.set("k", 7); }"#,
};

/// Saves whether it saw the key `k`.
const READER: Case = Case {
    lua: r#"function init() sys.store.set("seen", sys.store.get("k") == 7) end"#,
    rhai: r#"fn init() { sys.store.set("seen", sys.store.get("k") == 7); }"#,
};

#[test]
fn modules_of_one_name_share_their_data_and_other_names_do_not() {
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        run(language, store.clone(), ("clock", WRITER.source(language)));
        run(language, store.clone(), ("clock", READER.source(language)));
        run(language, store.clone(), ("other", READER.source(language)));

        let seen = |name| owner(store.as_ref(), name).get("seen");
        assert_eq!(seen("clock"), Some(Value::Bool(true)), "{language:?}");
        assert_eq!(seen("other"), Some(Value::Bool(false)), "{language:?}");
    }
}

#[test]
fn a_value_saved_in_a_directory_is_read_by_both_engines_after_a_restart() {
    for writer in BOTH {
        let home = TestHome::new("script-store");
        let directory = home.path().join("state");
        std::fs::create_dir(&directory).unwrap();
        let store = Arc::new(FileStore::new(&directory));
        run(writer, store.clone(), ("clock", WRITER.source(writer)));
        store.stop();

        for reader in BOTH {
            let restarted = Arc::new(FileStore::new(&directory));
            run(reader, restarted.clone(), ("clock", READER.source(reader)));

            let seen = owner(restarted.as_ref(), "clock").get("seen");
            assert_eq!(seen, Some(Value::Bool(true)), "{writer:?} to {reader:?}");
        }
    }
}

/// A store that notes which owners were opened.
#[derive(Default)]
struct Opened {
    store: MemoryStore,
    names: Mutex<Vec<String>>,
}

impl Store for Opened {
    fn open(&self, owner: &OwnerName) -> Arc<dyn OwnerStore> {
        let mut names = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        names.push(owner.as_str().to_string());
        drop(names);
        self.store.open(owner)
    }

    fn owners(&self) -> Result<BTreeSet<OwnerName>, ListError> {
        Ok(BTreeSet::new())
    }
}

#[test]
fn an_owner_is_opened_at_the_first_call_and_once() {
    let case = Case {
        lua: r#"function click() sys.store.set("k", sys.store.get("k")) sys.store.delete("k") end"#,
        rhai: r#"fn click(ctx) { sys.store.set("k", sys.store.get("k")); sys.store.delete("k"); }"#,
    };
    for language in BOTH {
        let store = Arc::new(Opened::default());
        let mut module = run(language, store.clone(), ("case", case.source(language)));
        assert!(store.names.lock().unwrap().is_empty(), "{language:?}");

        click(module.as_mut()).unwrap();
        click(module.as_mut()).unwrap();

        assert_eq!(*store.names.lock().unwrap(), ["case"], "{language:?}");
    }
}

const EVERYWHERE: Case = Case {
    lua: r#"
        function init() sys.store.set("init", true) end
        function refresh() sys.store.set("refresh", true) end
        function render(monitor)
            sys.store.set("render", true)
            return ui.text({ text = "ok" })
        end
        function click(ctx) sys.store.set("callback", true) end
    "#,
    rhai: r#"
        fn init() { sys.store.set("init", true); }
        fn refresh() { sys.store.set("refresh", true); }
        fn render(monitor) {
            sys.store.set("render", true);
            ui.text(#{ text: "ok" })
        }
        fn click(ctx) { sys.store.set("callback", true); }
    "#,
};

#[test]
fn sys_store_is_callable_in_init_refresh_render_and_callbacks() {
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        let mut module = run(
            language,
            store.clone(),
            ("case", EVERYWHERE.source(language)),
        );
        let hub = SignalHub::new(Config::default());
        let bar = cranky_module_runtime::ports::BarView::default();
        let monitor = MonitorId::new("DP-1");

        module.try_refresh(&hub, &[SignalKind::Time]).unwrap();
        module
            .try_render(&RenderContext::new(&monitor, &bar))
            .unwrap();
        click(module.as_mut()).unwrap();

        let saved = owner(store.as_ref(), "case");
        for call in ["init", "refresh", "render", "callback"] {
            assert_eq!(
                saved.get(call),
                Some(Value::Bool(true)),
                "{language:?} {call}"
            );
        }
    }
}

/// Uses `get` and `set` on maps other than `sys.store`.
const ORDINARY_MAPS: &str = r#"
    fn init() {
        let entries = #{a: 1};
        sys.store.set("read", entries.get("a"));
        sys.store.set("absent", type_of(entries.get("z")));
        entries.set("a", 2);
        entries.set("float", 2.5);
        entries.set("text", "x");
        entries.set("list", [1]);
        sys.store.set("entries", entries);
        try { entries.delete("a"); } catch (message) { sys.store.set("delete", message); }
    }
    fn refresh() {
        sys.store.set("monitor", sys.monitors.get("DP-1").id);
        sys.store.set("no_monitor", type_of(sys.monitors.get("HDMI-9")));
    }
"#;

#[test]
fn an_ordinary_rhai_map_keeps_get_and_set() {
    let store = Arc::new(MemoryStore::default());
    let mut module = run(Language::Rhai, store.clone(), ("case", ORDINARY_MAPS));
    let hub = hub_with_monitors();
    module.sync_monitors(&hub);

    module.try_refresh(&hub, &[SignalKind::Hyprland]).unwrap();

    let saved = owner(store.as_ref(), "case");
    let entries = map([
        ("a", Value::Integer(2)),
        ("float", Value::Float(2.5)),
        ("list", Value::List(vec![Value::Integer(1)])),
        ("text", text("x")),
    ]);
    assert_eq!(saved.get("read"), Some(Value::Integer(1)));
    assert_eq!(saved.get("absent"), Some(text("()")));
    assert_eq!(saved.get("entries"), Some(entries));
    let delete = "delete is only defined on sys.store";
    assert_message(saved.as_ref(), ("delete", delete), Language::Rhai);
    assert_eq!(saved.get("monitor"), Some(text("DP-1")));
    assert_eq!(saved.get("no_monitor"), Some(text("()")));
}

/// The upgrade `docs/bars.md` shows.
const UPGRADE: Case = Case {
    lua: r#"
        function init()
            if (sys.store.get("version") or 1) < 2 then
                local city = sys.store.get("city") -- version 1 saved one city
                sys.store.set("cities", city and { city } or {})
                sys.store.delete("city")
                sys.store.set("version", 2)
            end
        end
    "#,
    rhai: r#"
        fn init() {
            let version = sys.store.get("version");
            if version == () || version < 2 {
                let city = sys.store.get("city"); // version 1 saved one city
                sys.store.set("cities", if city == () { [] } else { [city] });
                sys.store.delete("city");
                sys.store.set("version", 2);
            }
        }
    "#,
};

#[test]
fn the_documented_upgrade_moves_the_old_key_once() {
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        let saved = owner(store.as_ref(), "case");
        saved.set("city", text("Porto")).unwrap();

        run(language, store.clone(), ("case", UPGRADE.source(language)));
        run(language, store.clone(), ("case", UPGRADE.source(language)));

        let cities = Value::List(vec![text("Porto")]);
        assert_eq!(saved.get("cities"), Some(cities), "{language:?}");
        assert_eq!(saved.get("city"), None, "{language:?}");
        assert_eq!(
            saved.get("version"),
            Some(Value::Integer(2)),
            "{language:?}"
        );
    }
}
