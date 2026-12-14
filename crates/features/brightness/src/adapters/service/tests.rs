//! Tests of the brightness service against a fake machine.
use super::*;
use async_trait::async_trait;
use cranky_config::domain::Config;
use cranky_events::state::brightness::BrightnessChange;
use cranky_test_utils::block_on;
use std::sync::Mutex;

use crate::ports::BrightnessError;

/// A machine with one internal panel backlight and one unrelated output; writes are recorded
/// and move the level.
struct FakeMachine {
    level: Mutex<u64>,
    writes: Mutex<Vec<(String, u64)>>,
    fail_writes: Mutex<Option<String>>,
}

impl FakeMachine {
    fn new(level: u64) -> Arc<Self> {
        Arc::new(Self {
            level: Mutex::new(level),
            writes: Mutex::new(Vec::new()),
            fail_writes: Mutex::new(None),
        })
    }

    fn writes(&self) -> Vec<(String, u64)> {
        self.writes.lock().unwrap().clone()
    }
}

#[async_trait]
impl BacklightSource for FakeMachine {
    async fn backlights(&self) -> Vec<Backlight> {
        let level = *self.level.lock().unwrap();
        vec![Backlight::new("panel_bl", level, 200).on_connector(Some("eDP-1".into()))]
    }

    async fn outputs(&self) -> Vec<String> {
        vec!["eDP-1".into(), "DP-1".into()]
    }
}

#[async_trait]
impl BacklightWriter for FakeMachine {
    async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
        let failure = self.fail_writes.lock().unwrap().clone();
        if let Some(reason) = failure {
            return Err(BrightnessError::Write(reason));
        }
        self.writes
            .lock()
            .unwrap()
            .push((device.to_string(), level));
        *self.level.lock().unwrap() = level;
        Ok(())
    }
}

fn service(machine: &Arc<FakeMachine>, hub: &SignalHub) -> BrightnessService {
    BrightnessService::new((machine.clone(), machine.clone()), hub)
}

fn percent_of(hub: &SignalHub, monitor: &str) -> Option<u8> {
    let state = hub.brightness_rx().borrow().clone();
    state.get(monitor).map(MonitorBrightness::percent)
}

#[test]
fn test_publish_lists_the_monitors_that_have_a_backlight_only() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    block_on(service(&machine, &hub).publish());
    assert_eq!(percent_of(&hub, "eDP-1"), Some(50));
    assert_eq!(percent_of(&hub, "DP-1"), None);
    let state = hub.brightness_rx().borrow().clone();
    assert_eq!(
        state.get("eDP-1").map(MonitorBrightness::device),
        Some("panel_bl")
    );
}

#[test]
fn test_publishing_an_unchanged_state_does_not_wake_modules() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    let brightness = service(&machine, &hub);
    block_on(brightness.publish());
    let mut receiver = hub.brightness_rx();
    receiver.mark_unchanged();
    block_on(brightness.publish());
    assert!(!receiver.has_changed().unwrap());
    *machine.level.lock().unwrap() = 120;
    block_on(brightness.publish());
    assert!(receiver.has_changed().unwrap());
}

#[test]
fn test_a_set_request_writes_the_level_of_that_percentage() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    let request = BrightnessRequest::new("eDP-1", BrightnessChange::Set(80));
    block_on(service(&machine, &hub).apply(&request));
    assert_eq!(machine.writes(), [("panel_bl".to_string(), 160)]);
}

#[test]
fn test_a_step_request_moves_from_the_level_read_now() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    let brightness = service(&machine, &hub);
    let down = BrightnessRequest::new("eDP-1", BrightnessChange::Step(-10));
    block_on(brightness.apply(&down));
    block_on(brightness.apply(&down));
    assert_eq!(
        machine.writes(),
        [("panel_bl".to_string(), 80), ("panel_bl".to_string(), 60)]
    );
}

#[test]
fn test_a_request_never_goes_below_the_minimum_level() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    let request = BrightnessRequest::new("eDP-1", BrightnessChange::Set(0));
    block_on(service(&machine, &hub).apply(&request));
    assert_eq!(machine.writes(), [("panel_bl".to_string(), 2)]);
}

#[test]
fn test_a_request_for_a_monitor_without_a_backlight_is_logged_and_writes_nothing() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    let request = BrightnessRequest::new("DP-1", BrightnessChange::Step(5));
    let logs = cranky_test_utils::capture_logs(|| {
        block_on(service(&machine, &hub).apply(&request));
    });
    assert!(logs.contains("DP-1, which has no backlight"), "{logs}");
    assert_eq!(machine.writes(), Vec::<(String, u64)>::new());
}

#[test]
fn test_a_failed_write_is_logged() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    *machine.fail_writes.lock().unwrap() = Some("read-only".into());
    let request = BrightnessRequest::new("eDP-1", BrightnessChange::Step(5));
    let logs = cranky_test_utils::capture_logs(|| {
        block_on(service(&machine, &hub).apply(&request));
    });
    assert!(
        logs.contains("Setting the brightness of eDP-1 failed"),
        "{logs}"
    );
}

#[test]
fn test_run_publishes_first_then_applies_requests_and_republishes_until_they_end() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    let (sender, receiver) = mpsc::unbounded_channel();
    sender
        .send(BrightnessRequest::new("eDP-1", BrightnessChange::Set(100)))
        .unwrap();
    drop(sender);
    block_on(service(&machine, &hub).run(receiver, Arc::new(Notify::new())));
    assert_eq!(machine.writes(), [("panel_bl".to_string(), 200)]);
    assert_eq!(percent_of(&hub, "eDP-1"), Some(100));
}

#[test]
fn test_a_change_behind_the_back_of_the_service_is_published_when_the_notify_wakes_it() {
    let hub = SignalHub::new(Config::default());
    let machine = FakeMachine::new(100);
    let (sender, receiver) = mpsc::unbounded_channel();
    let changed = Arc::new(Notify::new());
    let outside = (machine.clone(), changed.clone());
    let mut watching = hub.brightness_rx();
    block_on(async {
        let task = tokio::spawn(service(&machine, &hub).run(receiver, changed));
        watching.changed().await.unwrap();
        assert_eq!(percent_of(&hub, "eDP-1"), Some(50));
        *outside.0.level.lock().unwrap() = 40;
        outside.1.notify_one();
        watching.changed().await.unwrap();
        assert_eq!(percent_of(&hub, "eDP-1"), Some(20));
        drop(sender);
        task.await.unwrap();
    });
}
