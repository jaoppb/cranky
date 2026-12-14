//! Tests of the DDC/CI backlights against a fake transport and a fake drm tree.
use super::*;
use cranky_test_utils::{TestHome, block_on};
use std::collections::BTreeMap;
use std::sync::PoisonError;

/// What a fake display answers: its level and highest level, or the reason it refuses.
type Answer = Result<(u16, u16), String>;

/// The content of `mutex`, whatever happened to its holders.
fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
use std::os::unix::fs::symlink;

/// Displays by bus: their level and highest level, or the error reading them gives; every read
/// and write is recorded.
struct FakeTransport {
    displays: Mutex<BTreeMap<u32, Answer>>,
    reads: Mutex<Vec<u32>>,
    writes: Mutex<Vec<(u32, u16)>>,
    refuse_writes: Mutex<Option<String>>,
}

impl FakeTransport {
    fn new(displays: &[(u32, Answer)]) -> Arc<Self> {
        Arc::new(Self {
            displays: Mutex::new(displays.iter().cloned().collect()),
            reads: Mutex::new(Vec::new()),
            writes: Mutex::new(Vec::new()),
            refuse_writes: Mutex::new(None),
        })
    }

    fn reads(&self) -> Vec<u32> {
        held(&self.reads).clone()
    }

    fn writes(&self) -> Vec<(u32, u16)> {
        held(&self.writes).clone()
    }
}

impl DdcTransport for FakeTransport {
    fn read(&self, bus: u32) -> Result<(u16, u16), DdcError> {
        held(&self.reads).push(bus);
        let answer = held(&self.displays).get(&bus).cloned();
        match answer {
            Some(Ok(reading)) => Ok(reading),
            Some(Err(reason)) => Err(DdcError::Access(reason)),
            None => Err(DdcError::Unsupported("no display".into())),
        }
    }

    fn write(&self, bus: u32, value: u16) -> Result<(), DdcError> {
        let refusal = held(&self.refuse_writes).clone();
        if let Some(reason) = refusal {
            return Err(DdcError::Unsupported(reason));
        }
        held(&self.writes).push((bus, value));
        Ok(())
    }
}

/// A drm tree with an internal panel and the external outputs `DP-1` on bus 5 and `HDMI-A-1` on
/// bus 4.
fn drm_tree() -> TestHome {
    let home = TestHome::new("ddc-backlights");
    for (entry, bus) in [("card1-eDP-1", 3), ("card1-DP-1", 5), ("card1-HDMI-A-1", 4)] {
        let directory = home.path().join(entry);
        std::fs::create_dir_all(&directory).unwrap();
        symlink(format!("../../../i2c-{bus}"), directory.join("ddc")).unwrap();
    }
    home
}

fn ddc(home: &TestHome, transport: &Arc<FakeTransport>, refresh: Duration) -> DdcBacklights {
    DdcBacklights::refreshing(home.path(), transport.clone(), refresh)
}

/// Waits until `done` holds, polling the single-threaded runtime so spawned writers run.
async fn until(done: impl Fn() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the condition never held");
}

fn percents(backlights: &[Backlight]) -> Vec<(String, Option<&str>, u8)> {
    backlights
        .iter()
        .map(|backlight| {
            let own = (backlight.name().to_string(), backlight.connector());
            (own.0, own.1, backlight.percent())
        })
        .collect()
}

#[test]
fn test_external_outputs_that_answer_are_backlights_named_after_their_bus() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Ok((40, 100))), (4, Ok((10, 20)))]);
    let found = block_on(ddc(&home, &transport, REFRESH).backlights());
    assert_eq!(
        percents(&found),
        [
            ("ddc-5".to_string(), Some("DP-1"), 40),
            ("ddc-4".to_string(), Some("HDMI-A-1"), 50)
        ]
    );
    assert!(
        !transport.reads().contains(&3),
        "the internal panel is not asked"
    );
}

#[test]
fn test_the_outputs_are_the_external_ones() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[]);
    let outputs = block_on(ddc(&home, &transport, REFRESH).outputs());
    assert_eq!(outputs, ["DP-1", "HDMI-A-1"]);
}

#[test]
fn test_an_output_that_gives_no_brightness_is_left_out_and_asked_once() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Err("permission denied".into())), (4, Ok((10, 20)))]);
    let source = ddc(&home, &transport, Duration::ZERO);
    for _ in 0..3 {
        let found = block_on(source.backlights());
        assert_eq!(percents(&found).len(), 1);
    }
    let asked_on_5 = transport.reads().iter().filter(|bus| **bus == 5).count();
    assert_eq!(asked_on_5, 1);
}

#[test]
fn test_the_bus_is_not_read_again_before_the_refresh() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Ok((40, 100)))]);
    let source = ddc(&home, &transport, REFRESH);
    block_on(source.backlights());
    block_on(source.backlights());
    assert_eq!(transport.reads(), [5, 4]);
}

#[test]
fn test_a_change_on_the_monitor_is_seen_after_the_refresh() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Ok((40, 100)))]);
    let source = ddc(&home, &transport, Duration::ZERO);
    block_on(source.backlights());
    transport.displays.lock().unwrap().insert(5, Ok((70, 100)));
    let found = block_on(source.backlights());
    assert_eq!(percents(&found), [("ddc-5".to_string(), Some("DP-1"), 70)]);
}

#[test]
fn test_a_write_reaches_the_monitor_and_shows_at_once() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Ok((40, 100)))]);
    let source = ddc(&home, &transport, REFRESH);
    block_on(async {
        source.backlights().await;
        source.write("ddc-5", 65).await.unwrap();
        let found = source.backlights().await;
        assert_eq!(percents(&found), [("ddc-5".to_string(), Some("DP-1"), 65)]);
        until(|| transport.writes() == [(5, 65)]).await;
    });
}

#[test]
fn test_writes_queued_behind_a_slow_one_collapse_to_the_latest() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Ok((40, 100)))]);
    let source = ddc(&home, &transport, REFRESH);
    block_on(async {
        source.backlights().await;
        for value in [10, 20, 30, 50] {
            source.write("ddc-5", value).await.unwrap();
        }
        until(|| transport.writes().last() == Some(&(5, 50))).await;
    });
    let writes = transport.writes();
    assert!(writes.len() < 4, "every request was written: {writes:?}");
}

#[test]
fn test_a_write_to_a_device_that_is_not_a_ddc_display_is_refused() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Ok((40, 100)))]);
    let source = ddc(&home, &transport, REFRESH);
    block_on(source.backlights());
    for device in ["ddc-9", "ddc-x", "intel_backlight"] {
        assert!(block_on(source.write(device, 5)).is_err(), "{device}");
    }
    assert_eq!(transport.writes(), Vec::<(u32, u16)>::new());
}

#[test]
fn test_a_failed_write_is_read_back_from_the_monitor() {
    let home = drm_tree();
    let transport = FakeTransport::new(&[(5, Ok((40, 100)))]);
    let source = ddc(&home, &transport, REFRESH);
    *transport.refuse_writes.lock().unwrap() = Some("busy".into());
    block_on(async {
        source.backlights().await;
        source.write("ddc-5", 90).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let found = source.backlights().await;
        assert_eq!(percents(&found), [("ddc-5".to_string(), Some("DP-1"), 40)]);
    });
}
