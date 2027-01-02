use super::*;
use crate::adapters::lock;
use crate::domain::{StoreError, Value};
use cranky_test_utils::{TestHome, capture_logs};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// A time that moves only when the test says so.
#[derive(Clone)]
struct Manual(Arc<Mutex<Instant>>);

impl Manual {
    fn advance(&self, span: Duration) {
        let mut now = lock(&self.0);
        *now = now.checked_add(span).unwrap();
    }
}

impl Clock for Manual {
    fn now(&self) -> Instant {
        *lock(&self.0)
    }
}

/// A store on a throwaway state directory with a time of the test's own and no writer thread:
/// [`Bench::pass`] does its work.
struct Bench {
    home: TestHome,
    clock: Manual,
    store: FileStore,
}

impl Bench {
    fn new() -> Self {
        let home = TestHome::new("store");
        let clock = Manual(Arc::new(Mutex::new(Instant::now())));
        let writer = Writer::new(home.path().join(FOLDER), Box::new(clock.clone()));
        let store = FileStore {
            writer: Arc::new(writer.without_thread()),
        };
        Self { home, clock, store }
    }

    fn open(&self, name: &str) -> Arc<dyn OwnerStore> {
        open(&self.store, name)
    }

    /// Moves the time and writes what is due then.
    fn pass(&self, millis: u64) {
        self.clock.advance(Duration::from_millis(millis));
        self.store.writer.write_due();
    }

    fn file(&self, name: &str) -> PathBuf {
        self.home.path().join(FOLDER).join(name)
    }

    fn text(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.file(name)).ok()
    }

    /// Puts `content` in the file `name`, as a run before this one would have.
    fn plant(&self, name: &str, content: &str) {
        let file = self.file(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    /// A second store on the same directory: what a restart reads.
    fn restarted(&self) -> FileStore {
        self.store.stop();
        FileStore::new(self.home.path())
    }
}

fn open(store: &FileStore, name: &str) -> Arc<dyn OwnerStore> {
    store.open(&OwnerName::parse(name).unwrap())
}

fn every_kind() -> Vec<(&'static str, Value)> {
    let list = Value::List(vec![Value::Null, Value::Integer(2)]);
    vec![
        ("null", Value::Null),
        ("bool", Value::Bool(true)),
        ("least", Value::Integer(i64::MIN)),
        ("one", Value::Integer(1)),
        ("float_one", Value::Float(1.0)),
        // One serde_json reads a bit off without `float_roundtrip`.
        ("precise", Value::Float(1.0 / 3.0 * 1e-300)),
        ("hard", Value::Float(f64::from_bits(0x3FB9_9999_9999_999B))),
        ("largest", Value::Float(f64::MAX)),
        ("text", Value::Text("a \"b\" é\n".to_string())),
        ("list", list.clone()),
        (
            "map",
            Value::Map(BTreeMap::from([("in".to_string(), list)])),
        ),
    ]
}

#[test]
fn test_every_kind_of_value_is_read_back_after_a_restart() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    for (key, value) in every_kind() {
        owner.set(key, value).unwrap();
    }

    let after = open(&bench.restarted(), "clock");

    for (key, value) in every_kind() {
        assert_eq!(after.get(key), Some(value), "{key}");
    }
}

#[test]
fn test_two_owners_never_see_each_others_keys() {
    let bench = Bench::new();
    bench.open("clock").set("k", Value::Integer(1)).unwrap();
    bench.open("battery").set("k", Value::Integer(2)).unwrap();

    let after = bench.restarted();

    assert_eq!(open(&after, "clock").get("k"), Some(Value::Integer(1)));
    assert_eq!(open(&after, "battery").get("k"), Some(Value::Integer(2)));
}

#[test]
fn test_a_change_is_read_at_once_and_written_after_a_quiet_second() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    owner.set("k", Value::Integer(1)).unwrap();
    assert_eq!(owner.get("k"), Some(Value::Integer(1)));

    bench.pass(999);

    assert_eq!(bench.text("clock.json"), None);
    bench.pass(1);
    let written = r#"{"v":1,"data":{"k":1}}"#;
    assert_eq!(bench.text("clock.json").as_deref(), Some(written));
}

#[test]
fn test_changes_within_a_second_are_one_write() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    for number in 1..=3 {
        owner.set("k", Value::Integer(number)).unwrap();
        bench.pass(600);
        assert_eq!(bench.text("clock.json"), None, "after change {number}");
    }

    bench.pass(400);

    assert!(bench.text("clock.json").unwrap().contains(r#""k":3"#));
    fs::remove_file(bench.file("clock.json")).unwrap();
    bench.pass(10_000);
    assert_eq!(bench.text("clock.json"), None);
}

#[test]
fn test_a_value_changed_without_pause_is_written_within_five_seconds() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    for number in 0..10 {
        owner.set("k", Value::Integer(number)).unwrap();
        bench.pass(500);
    }

    assert!(bench.text("clock.json").is_some());
}

#[test]
fn test_the_folder_and_the_file_are_private() {
    let bench = Bench::new();
    bench.plant("clock.json.tmp", "left over");
    fs::set_permissions(
        bench.file("clock.json.tmp"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    bench.open("clock").set("k", Value::Null).unwrap();

    bench.pass(1000);

    let mode = |name: &str| fs::metadata(bench.file(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(""), 0o700);
    assert_eq!(mode("clock.json"), 0o600);
    assert!(!bench.file("clock.json.tmp").exists());
}

#[test]
fn test_a_failed_write_of_the_temporary_file_leaves_the_old_file_whole() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    owner.set("k", Value::Integer(1)).unwrap();
    bench.pass(1000);
    let old = bench.text("clock.json");
    fs::create_dir(bench.file("clock.json.tmp")).unwrap();
    owner.set("k", Value::Integer(2)).unwrap();

    bench.pass(1000);

    assert_eq!(bench.text("clock.json"), old);
}

#[test]
fn test_stopping_writes_what_is_pending_and_later_changes_stay_in_memory() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    owner.set("k", Value::Integer(1)).unwrap();

    bench.store.stop();

    assert!(bench.text("clock.json").unwrap().contains(r#""k":1"#));
    owner.set("k", Value::Integer(2)).unwrap();
    assert_eq!(owner.get("k"), Some(Value::Integer(2)));
}

#[test]
fn test_dropping_the_store_writes_what_is_pending() {
    let home = TestHome::new("store-drop");
    let store = FileStore::new(home.path());
    open(&store, "clock").set("k", Value::Null).unwrap();

    drop(store);

    assert!(home.path().join("data/clock.json").exists());
}

#[test]
fn test_the_thread_writes_on_its_own() {
    let home = TestHome::new("store-thread");
    let store = FileStore::new(home.path());
    let file = home.path().join("data/clock.json");
    open(&store, "clock").set("k", Value::Null).unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    while !file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }

    assert!(file.exists());
}

#[test]
fn test_the_thread_starts_with_the_first_change_and_not_after_a_stop() {
    let home = TestHome::new("store-start");
    let store = FileStore::new(home.path());
    let owner = open(&store, "clock");
    assert_eq!(owner.get("k"), None);
    owner.delete("k").unwrap();
    assert!(!store.writer.has_thread());
    owner.set("k", Value::Null).unwrap();
    assert!(store.writer.has_thread());

    store.stop();
    owner.set("k", Value::Integer(1)).unwrap();

    assert!(!store.writer.has_thread());
}

#[test]
fn test_an_owner_that_becomes_empty_has_its_file_deleted() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    owner.set("k", Value::Null).unwrap();
    bench.pass(1000);
    owner.delete("k").unwrap();

    bench.pass(1000);

    assert!(!bench.file("clock.json").exists());
}

#[test]
fn test_nothing_is_created_or_started_until_something_changes() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    assert_eq!(owner.get("k"), None);
    owner.delete("k").unwrap();

    bench.store.stop();

    assert!(bench.home.is_empty());
}

#[test]
fn test_clear_empties_deletes_every_file_and_wakes_only_its_waiters() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    let waiter = owner.cleared();
    let other = bench.open("battery").cleared();
    owner.set("k", Value::Null).unwrap();
    bench.pass(1000);
    bench.plant("clock.json.bad", "x");
    bench.plant("clock.json.tmp", "x");
    assert!(!waiter.has_changed().unwrap(), "a set woke the waiter");

    owner.clear().unwrap();

    assert_eq!(owner.get("k"), None);
    for name in ["clock.json", "clock.json.bad", "clock.json.tmp"] {
        assert!(!bench.file(name).exists(), "{name}");
    }
    assert!(!other.has_changed().unwrap());
    bench.pass(10_000);
    assert!(!bench.file("clock.json").exists(), "the file came back");
}

#[test]
fn test_a_waiter_that_starts_waiting_after_the_clear_is_woken() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    let mut waiter = owner.cleared();
    owner.clear().unwrap();

    cranky_test_utils::block_on(waiter.changed()).unwrap();

    assert_eq!(*waiter.borrow(), 1);
}

#[test]
fn test_the_owners_include_one_whose_data_is_not_written_yet() {
    let bench = Bench::new();
    bench.plant("weather.json", "{}");

    bench.open("clock").set("city", Value::Integer(1)).unwrap();

    assert_eq!(bench.text("clock.json"), None);
    let owners = bench.store.owners().unwrap();
    let names: Vec<&str> = owners.iter().map(OwnerName::as_str).collect();
    assert_eq!(names, ["clock", "weather"]);
}

#[test]
fn test_a_set_before_a_clear_is_not_written_after_it() {
    let bench = Bench::new();
    let owner = bench.open("clock");
    owner.set("k", Value::Null).unwrap();

    owner.clear().unwrap();
    bench.pass(10_000);

    assert!(!bench.file("clock.json").exists());
}

#[test]
fn test_a_clear_that_cannot_delete_says_so_and_deletes_later() {
    let bench = Bench::new();
    bench.plant("clock.json", r#"{"v":1,"data":{"k":1}}"#);
    let owner = bench.open("clock");
    let waiter = owner.cleared();
    fs::create_dir(bench.file("clock.json.bad")).unwrap();

    let refused = owner.clear();

    assert!(matches!(refused, Err(StoreError::NotDeleted { .. })));
    assert_eq!(owner.get("k"), None);
    assert!(waiter.has_changed().unwrap());
    fs::remove_dir(bench.file("clock.json.bad")).unwrap();
    bench.plant("clock.json.bad", "x");
    bench.pass(999);
    assert!(
        bench.file("clock.json.bad").exists(),
        "tried before the wait ended"
    );
    bench.pass(1);
    assert!(!bench.file("clock.json.bad").exists());
}

/// Opens `clock` over the bad file `plant` made and checks what a bad file leads to.
fn assert_set_aside(plant: impl FnOnce(&Bench), reason: &str) {
    let bench = Bench::new();
    bench.plant("clock.json.bad", "an older one");
    fs::remove_file(bench.file("clock.json.bad")).unwrap();
    plant(&bench);
    let mut opened = None;

    let logs = capture_logs(|| opened = Some(bench.open("clock")));

    let owner = opened.unwrap();
    assert_eq!(owner.get("k"), None, "{reason}");
    assert!(bench.file("clock.json.bad").exists(), "{reason}");
    assert!(!bench.file("clock.json").exists(), "{reason}");
    assert_eq!(logs.matches("WARN").count(), 1, "{logs}");
    assert!(
        logs.contains(reason) && logs.contains("clock.json"),
        "{logs}"
    );
    owner.set("k", Value::Null).unwrap();
    bench.pass(1000);
    assert!(bench.file("clock.json").is_file(), "{reason}");
}

#[test]
fn test_each_kind_of_bad_file_starts_the_owner_empty_and_is_kept_aside() {
    let content = |text: &'static str| move |bench: &Bench| bench.plant("clock.json", text);

    assert_set_aside(content("{"), "not JSON");
    assert_set_aside(content("[1]"), "not the shape");
    assert_set_aside(content(r#"{"v":2,"data":{}}"#), "unknown version 2");
    assert_set_aside(
        |bench| fs::create_dir(bench.file("clock.json")).unwrap(),
        "not a regular file",
    );
    assert_set_aside(
        |bench| bench.plant("clock.json", &" ".repeat(65_537)),
        "larger than",
    );
}

#[test]
fn test_a_file_over_the_limit_is_set_aside_without_being_read() {
    // It cannot be opened, so only its size can be what is wrong with it.
    assert_set_aside(
        |bench| {
            bench.plant("clock.json", &" ".repeat(65_537));
            let none = fs::Permissions::from_mode(0o000);
            fs::set_permissions(bench.file("clock.json"), none).unwrap();
        },
        "larger than",
    );
}

#[test]
fn test_an_unreadable_file_is_set_aside() {
    assert_set_aside(
        |bench| {
            bench.plant("clock.json", "{}");
            let none = fs::Permissions::from_mode(0o000);
            fs::set_permissions(bench.file("clock.json"), none).unwrap();
        },
        "cannot be read",
    );
}

#[test]
fn test_a_newer_bad_file_replaces_the_older_one() {
    let bench = Bench::new();
    bench.plant("clock.json.bad", "older");
    bench.plant("clock.json", "newer");

    bench.open("clock");

    assert_eq!(bench.text("clock.json.bad").as_deref(), Some("newer"));
}

#[test]
fn test_a_disk_that_fails_is_warned_of_once_waited_out_and_reported_back() {
    let bench = Bench::new();
    // A file where the folder goes: it cannot be made private.
    fs::write(bench.home.path().join(FOLDER), "").unwrap();
    let owner = bench.open("clock");
    let failing = capture_logs(|| {
        owner.set("k", Value::Integer(1)).unwrap();
        bench.pass(1000);
        bench.pass(1000);
        bench.pass(1999);
    });
    assert_eq!(owner.get("k"), Some(Value::Integer(1)));
    assert_eq!(failing.matches("WARN").count(), 1, "{failing}");
    fs::remove_file(bench.home.path().join(FOLDER)).unwrap();

    // Failures at 1 s and 2 s: the next try is at 4 s, and the time is at 3.999 s.
    let working = capture_logs(|| {
        bench.pass(0);
        assert!(
            !bench.file("clock.json").exists(),
            "tried before the wait ended"
        );
        bench.pass(1);
        owner.set("k", Value::Integer(2)).unwrap();
        bench.pass(1000);
    });

    assert!(bench.text("clock.json").unwrap().contains(r#""k":2"#));
    assert_eq!(working.matches("written again").count(), 1, "{working}");
}

#[test]
fn test_stop_tries_once_even_during_a_wait() {
    let bench = Bench::new();
    fs::write(bench.home.path().join(FOLDER), "").unwrap();
    let owner = bench.open("clock");
    owner.set("k", Value::Null).unwrap();
    bench.pass(1000);
    fs::remove_file(bench.home.path().join(FOLDER)).unwrap();

    bench.store.stop();

    assert!(bench.file("clock.json").exists());
}

#[test]
fn test_an_owner_that_keeps_failing_does_not_keep_the_others_from_the_disk() {
    let bench = Bench::new();
    bench.plant("a.json.tmp/in-the-way", "");
    bench.open("a").set("k", Value::Null).unwrap();
    bench.open("b").set("k", Value::Null).unwrap();

    bench.pass(1000);

    assert!(bench.file("b.json").exists());
    assert!(!bench.file("a.json").exists());
}

#[test]
fn test_a_bad_file_that_cannot_be_renamed_is_replaced_by_the_next_write() {
    let bench = Bench::new();
    bench.plant("clock.json.bad/in-the-way", "");
    bench.plant("clock.json", "{");
    let mut opened = None;

    let logs = capture_logs(|| opened = Some(bench.open("clock")));

    assert!(logs.contains("could not be renamed"), "{logs}");
    opened.unwrap().set("k", Value::Null).unwrap();
    bench.pass(1000);
    assert!(bench.text("clock.json").unwrap().contains(r#""k":null"#));
}
