//! `sys.store` saves and reads the same values from a Lua and from a Rhai script.
use super::store_test_support::{BOTH, Case, Language, map, owner, run, text};
use cranky_store::adapters::MemoryStore;
use cranky_store::domain::Value;
use std::sync::Arc;

const KINDS: Case = Case {
    lua: r#"
        function init()
            sys.store.set("bool", true)
            sys.store.set("integer", 1)
            sys.store.set("float", 1.0)
            sys.store.set("text", "répondre")
            sys.store.set("list", {1, "two", {3.5}})
            sys.store.set("map", {a = {b = false}})
            sys.store.set("empty", {})
        end
    "#,
    rhai: r#"
        fn init() {
            sys.store.set("bool", true);
            sys.store.set("integer", 1);
            sys.store.set("float", 1.0);
            sys.store.set("text", "répondre");
            sys.store.set("list", [1, "two", [3.5]]);
            sys.store.set("map", #{a: #{b: false}});
            sys.store.set("empty", []);
        }
    "#,
};

/// Saves every value it reads again under `copy_<key>`.
const COPY: Case = Case {
    lua: r#"
        function init()
            for _, key in ipairs({"bool", "integer", "float", "text", "list", "map", "empty"}) do
                sys.store.set("copy_" .. key, sys.store.get(key))
            end
        end
    "#,
    rhai: r#"
        fn init() {
            for key in ["bool", "integer", "float", "text", "list", "map", "empty"] {
                sys.store.set("copy_" + key, sys.store.get(key));
            }
        }
    "#,
};

fn kinds() -> [(&'static str, Value); 7] {
    let list = vec![
        Value::Integer(1),
        text("two"),
        Value::List(vec![Value::Float(3.5)]),
    ];
    [
        ("bool", Value::Bool(true)),
        ("integer", Value::Integer(1)),
        ("float", Value::Float(1.0)),
        ("text", text("répondre")),
        ("list", Value::List(list)),
        ("map", map([("a", map([("b", Value::Bool(false))]))])),
        ("empty", Value::List(Vec::new())),
    ]
}

#[test]
fn every_kind_of_value_is_saved_and_read_back_as_it_was() {
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        run(language, store.clone(), ("case", KINDS.source(language)));
        run(language, store.clone(), ("case", COPY.source(language)));

        let saved = owner(store.as_ref(), "case");
        for (key, value) in kinds() {
            assert_eq!(saved.get(key), Some(value.clone()), "{language:?} {key}");
            let copy = saved.get(&format!("copy_{key}"));
            assert_eq!(copy, Some(value), "{language:?} copy of {key}");
        }
    }
}

const NILS: Case = Case {
    lua: r#"
        function init()
            sys.store.set("list", {1, nil, {nil, 2}})
            local read = sys.store.get("list")
            sys.store.set("positions", {read[1], read[3][2]})
            sys.store.set("again", read)
        end
    "#,
    rhai: r#"
        fn init() {
            sys.store.set("list", [1, (), [(), 2]]);
            let read = sys.store.get("list");
            sys.store.set("positions", [read[0], read[2][1]]);
            sys.store.set("again", read);
        }
    "#,
};

#[test]
fn a_nil_inside_a_list_keeps_its_position() {
    let inner = Value::List(vec![Value::Null, Value::Integer(2)]);
    let list = Value::List(vec![Value::Integer(1), Value::Null, inner]);
    let positions = Value::List(vec![Value::Integer(1), Value::Integer(2)]);
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        run(language, store.clone(), ("case", NILS.source(language)));

        let saved = owner(store.as_ref(), "case");
        assert_eq!(saved.get("list"), Some(list.clone()), "{language:?}");
        assert_eq!(saved.get("again"), Some(list.clone()), "{language:?}");
        assert_eq!(
            saved.get("positions"),
            Some(positions.clone()),
            "{language:?}"
        );
    }
}

#[test]
fn a_lua_table_with_positions_and_gaps_reads_back_at_the_same_positions() {
    let store = Arc::new(MemoryStore::default());
    let source = r#"
        function init()
            sys.store.set("sparse", {[5] = "x"})
            sys.store.set("fifth", sys.store.get("sparse")[5])
        end
    "#;

    run(Language::Lua, store.clone(), ("case", source));

    let saved = owner(store.as_ref(), "case");
    let mut list = vec![Value::Null; 4];
    list.push(text("x"));
    assert_eq!(saved.get("sparse"), Some(Value::List(list)));
    assert_eq!(saved.get("fifth"), Some(text("x")));
}

const REMOVE: Case = Case {
    lua: r#"
        function init()
            sys.store.set("by_nil", 1)
            sys.store.set("by_delete", 1)
            sys.store.set("by_nil", nil)
            sys.store.delete("by_delete")
            sys.store.delete("never_there")
            sys.store.set("gone", sys.store.get("by_nil") == nil and sys.store.get("by_delete") == nil)
        end
    "#,
    rhai: r#"
        fn init() {
            sys.store.set("by_nil", 1);
            sys.store.set("by_delete", 1);
            sys.store.set("by_nil", ());
            sys.store.delete("by_delete");
            sys.store.delete("never_there");
            sys.store.set("gone", sys.store.get("by_nil") == () && sys.store.get("by_delete") == ());
        }
    "#,
};

#[test]
fn set_to_nil_and_delete_remove_a_key() {
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        run(language, store.clone(), ("case", REMOVE.source(language)));

        let saved = owner(store.as_ref(), "case");
        assert_eq!(saved.get("gone"), Some(Value::Bool(true)), "{language:?}");
        assert_eq!(saved.get("by_nil"), None, "{language:?}");
        assert_eq!(saved.get("by_delete"), None, "{language:?}");
    }
}

/// Changes what `get` returned and reads the key again.
const COPIES: Case = Case {
    lua: r#"
        function init()
            sys.store.set("map", {a = 1})
            local first = sys.store.get("map")
            first.a = 2
            sys.store.set("second", sys.store.get("map"))
        end
    "#,
    rhai: r#"
        fn init() {
            sys.store.set("map", #{a: 1});
            let first = sys.store.get("map");
            first.a = 2;
            sys.store.set("second", sys.store.get("map"));
        }
    "#,
};

#[test]
fn changing_what_get_returned_changes_nothing_saved() {
    for language in BOTH {
        let store = Arc::new(MemoryStore::default());
        run(language, store.clone(), ("case", COPIES.source(language)));

        let second = owner(store.as_ref(), "case").get("second");
        assert_eq!(
            second,
            Some(map([("a", Value::Integer(1))])),
            "{language:?}"
        );
    }
}
