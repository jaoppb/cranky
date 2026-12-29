//! `sys.store` refuses the same calls, with the same message, from a Lua and from a Rhai script.
use super::store_test_support::{
    BOTH, Case, Language, assert_message, init, loaded, owner, run, text,
};
use cranky_store::adapters::MemoryStore;
use cranky_store::domain::Value;
use std::sync::Arc;

/// Saves the error of each refused call under its label.
const REFUSED: Case = Case {
    lua: r#"
        local function refused(label, call)
            local ok, message = pcall(call)
            sys.store.set(label, ok and "accepted" or tostring(message))
        end
        function init()
            sys.store.set("k", "old")
            local deep = 1
            for _ = 1, 17 do deep = {deep} end
            local long = string.rep("a", 70000)
            refused("function", function() sys.store.set("k", function() end) end)
            refused("nested_function", function() sys.store.set("k", {print}) end)
            refused("nan", function() sys.store.set("k", 0 / 0) end)
            refused("infinite", function() sys.store.set("k", {1 / 0}) end)
            refused("deep", function() sys.store.set("k", deep) end)
            refused("empty_key", function() sys.store.set("", 1) end)
            refused("long_key", function() sys.store.set(string.rep("k", 129), 1) end)
            refused("delete_empty_key", function() sys.store.delete("") end)
            refused("large", function() sys.store.set("k", long) end)
        end
    "#,
    rhai: r#"
        fn init() {
            sys.store.set("k", "old");
            let deep = 1;
            for level in 0..17 { deep = [deep]; }
            let long = "a";
            for doubling in 0..17 { long += long; }
            let long_key = "";
            for index in 0..129 { long_key += "k"; }
            try { sys.store.set("k", || 1); } catch (message) { sys.store.set("function", message); }
            try { sys.store.set("k", [|| 1]); } catch (message) { sys.store.set("nested_function", message); }
            try { sys.store.set("k", 0.0 / 0.0); } catch (message) { sys.store.set("nan", message); }
            try { sys.store.set("k", [1.0 / 0.0]); } catch (message) { sys.store.set("infinite", message); }
            try { sys.store.set("k", deep); } catch (message) { sys.store.set("deep", message); }
            try { sys.store.set("", 1); } catch (message) { sys.store.set("empty_key", message); }
            try { sys.store.set(long_key, 1); } catch (message) { sys.store.set("long_key", message); }
            try { sys.store.delete(""); } catch (message) { sys.store.set("delete_empty_key", message); }
            try { sys.store.set("k", long); } catch (message) { sys.store.set("large", message); }
        }
    "#,
};

fn refusals() -> [(&'static str, String); 9] {
    let about_k = |reason: &str| format!("sys.store: key \"k\": {reason}");
    let unsupported = about_k("a function or userdata cannot be saved");
    let not_finite = about_k("the value holds a number that is not finite");
    let empty = "sys.store: key \"\" must be 1 to 128 bytes".to_string();
    [
        ("function", unsupported.clone()),
        ("nested_function", unsupported),
        ("nan", not_finite.clone()),
        ("infinite", not_finite),
        ("deep", about_k("the value nests over 16 deep")),
        ("empty_key", empty.clone()),
        (
            "long_key",
            format!(
                "sys.store: key \"{}\" must be 1 to 128 bytes",
                "k".repeat(129)
            ),
        ),
        ("delete_empty_key", empty),
        ("large", about_k("the saved data would be over 64 KiB")),
    ]
}

#[test]
fn a_refused_call_is_the_same_script_error_and_changes_nothing() {
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        run(language, store.clone(), ("case", REFUSED.source(language)));

        let saved = owner(store.as_ref(), "case");
        assert_eq!(saved.get("k"), Some(text("old")), "{language:?}");
        for (label, expected) in refusals() {
            assert_message(saved.as_ref(), (label, &expected), language);
        }
    }
}

/// Saves the error of each value only Lua can hold.
const LUA_ONLY: &str = r#"
    local function refused(label, call)
        local ok, message = pcall(call)
        sys.store.set(label, ok and "accepted" or tostring(message))
    end
    function init()
        local itself = {}
        itself[1] = itself
        local leaf = {1, 2, 3, 4, 5, 6, 7, 8}
        for _ = 1, 8 do leaf = {leaf, leaf, leaf, leaf, leaf, leaf, leaf, leaf} end
        refused("bytes", function() sys.store.set("k", "\255") end)
        refused("bytes_key", function() sys.store.set("k", {["\255"] = 1}) end)
        refused("number_key", function() sys.store.set("k", {a = 1, [2] = 3}) end)
        refused("thread", function() sys.store.set("k", coroutine.create(print)) end)
        refused("itself", function() sys.store.set("k", itself) end)
        refused("far", function() sys.store.set("k", {[1000000000] = 1}) end)
        refused("shared", function() sys.store.set("k", leaf) end)
        refused("key", function() sys.store.get(3) end)
    end
"#;

/// What [`LUA_ONLY`] is told for each call.
fn lua_only_refusals() -> [(&'static str, &'static str); 8] {
    let utf8 = "key \"k\": text that is not UTF-8 cannot be saved";
    let large = "key \"k\": the saved data would be over 64 KiB";
    [
        ("bytes", utf8),
        ("bytes_key", utf8),
        ("number_key", "key \"k\": a saved map needs text keys"),
        (
            "thread",
            "key \"k\": a function or userdata cannot be saved",
        ),
        ("itself", "key \"k\": the value nests over 16 deep"),
        ("far", large),
        ("shared", large),
        ("key", "sys.store: a key must be text in UTF-8"),
    ]
}

#[test]
fn what_only_lua_can_hold_is_refused_too() {
    let store = Arc::new(MemoryStore::default());

    run(Language::Lua, store.clone(), ("case", LUA_ONLY));

    let saved = owner(store.as_ref(), "case");
    for (label, message) in lua_only_refusals() {
        assert_message(saved.as_ref(), (label, message), Language::Lua);
    }
    assert_eq!(saved.get("k"), None);
}

/// Saves a value of sixteen lists, one inside the other.
const SIXTEEN: Case = Case {
    lua: r#"
        function init()
            local deep = 1
            for _ = 1, 16 do deep = {deep} end
            sys.store.set("deep", deep)
        end
    "#,
    rhai: r#"
        fn init() {
            let deep = 1;
            for level in 0..16 { deep = [deep]; }
            sys.store.set("deep", deep);
        }
    "#,
};

#[test]
fn sixteen_levels_are_saved_by_both_engines() {
    let deep = (0..16).fold(Value::Integer(1), |value, _| Value::List(vec![value]));
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        run(language, store.clone(), ("case", SIXTEEN.source(language)));

        let saved = owner(store.as_ref(), "case").get("deep");
        assert_eq!(saved, Some(deep.clone()), "{language:?}");
    }
}

/// A script for each function of `sys.store`.
const ONE_CALL_EACH: [Case; 3] = [
    Case {
        lua: r#"function init() sys.store.get("k") end"#,
        rhai: r#"fn init() { sys.store.get("k"); }"#,
    },
    Case {
        lua: r#"function init() sys.store.set("k", 1) end"#,
        rhai: r#"fn init() { sys.store.set("k", 1); }"#,
    },
    Case {
        lua: r#"function init() sys.store.delete("k") end"#,
        rhai: r#"fn init() { sys.store.delete("k"); }"#,
    },
];

#[test]
fn a_reserved_or_unfit_module_name_gets_an_error_from_every_call() {
    let long = "a".repeat(65);
    for (language, name) in BOTH
        .into_iter()
        .flat_map(|language| ["cranky.x", "my clock", &long].map(|name| (language, name)))
    {
        for case in &ONE_CALL_EACH {
            let store = Arc::new(MemoryStore::default());
            let mut module = loaded(language, store, (name, case.source(language)));

            let error = init(module.as_mut()).unwrap_err().to_string();

            let expected = format!("sys.store: the module {name:?} cannot save data");
            assert!(error.contains(&expected), "{language:?}: {error}");
        }
    }
}
