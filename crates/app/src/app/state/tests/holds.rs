//! A show is published only once a round of "render and answer" over the surface's modules
//! changed nothing, or its time ran out.

use super::fakes::{RecordingDisplay, RecordingSni};
use super::fixtures::{TestApp, app_over, clock_laid_out_on, key};
use super::reload::bar_and_clock;
use crate::app::registry::WatchLayoutSender;
use crate::app::state::run_loop::{LoopPorts, SignalReceivers, Wakeup};
use cranky_config::adapters::dto::ConfigDto;
use cranky_config::domain::{Config, Visibility};
use cranky_config::ports::FontValidatorPort;
use cranky_control::domain::{BarSelector, BarVerb, ControlCommand, ControlRequest};
use cranky_control::messages::ControlEvent;
use cranky_events::signals::{BarSite, SignalHub};
use cranky_module_runtime::ports::{LayoutEvent, ModulePanic};
use cranky_primitives::geometry::{Scale, Size};
use cranky_primitives::{BarName, ModuleId, ModuleName, MonitorId};
use cranky_render::vdom::domain::{BarCommand, BarVerb as ScriptVerb, UiCommand};
use cranky_test_utils::capture_logs;
use cranky_wayland::ports::SurfaceWait;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, oneshot, watch};

struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

const BAR: ModuleId = ModuleId::new(0);
const CLOCK: ModuleId = ModuleId::new(1);

/// `main`, sized by its content, configured `visible`.
fn config(visible: &str) -> Config {
    sized_config(visible, "\"auto\"")
}

/// `main`, `height` high, configured `visible`.
fn sized_config(visible: &str, height: &str) -> Config {
    let toml =
        format!("[surface.main]\nmodule = \"bar\"\nvisible = {visible}\nheight = {height}\n");
    toml::from_str::<ConfigDto>(&toml)
        .unwrap()
        .into_domain(&AnyFont)
        .unwrap()
}

/// An app whose surface `main` runs `bar` and `clock`, with what each was asked.
struct World {
    app: TestApp,
    hub: Arc<SignalHub>,
    requests: [watch::Receiver<u64>; 2],
    events: broadcast::Receiver<ControlEvent>,
    display: RecordingDisplay,
}

impl World {
    /// The world of a surface configured `visible`, on DP-1, before it is reconciled.
    fn new(visible: &str) -> Self {
        Self::with_config(config(visible))
    }

    /// The world of `config`, on DP-1, before it is reconciled.
    fn with_config(config: Config) -> Self {
        let mut registry = bar_and_clock();
        registry.module_ids = vec![BAR, CLOCK];
        registry.module_keys = HashMap::from([(BAR, key("bar")), (CLOCK, key("clock"))]);
        registry.resolve_site = Box::new(|_, _| Some(CLOCK));
        let (bar, bar_requests) = WatchLayoutSender::observed();
        let (clock, clock_requests) = WatchLayoutSender::observed();
        registry.senders = HashMap::from([(BAR, bar), (CLOCK, clock)]);
        let (mut app, hub) = app_over(config, registry);
        let (events_tx, events) = broadcast::channel(16);
        app.set_control_events(events_tx);
        let scales = HashMap::from([(MonitorId::new("DP-1"), Scale::new(1.0))]);
        hub.monitor_scales_tx().send(scales).unwrap();
        Self {
            app,
            hub,
            requests: [bar_requests, clock_requests],
            events,
            display: RecordingDisplay::new(),
        }
    }

    /// The world once the surface was first published.
    fn started(visible: &str) -> Self {
        Self::started_on(config(visible))
    }

    fn started_on(config: Config) -> Self {
        let mut world = Self::with_config(config);
        world.app.reconcile_bar_states();
        world.advance();
        world
    }

    fn advance(&mut self) {
        self.app.advance_holds(&mut self.display);
    }

    fn visibility(&self) -> Visibility {
        let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
        self.hub.bars_rx().borrow()[&site].visibility()
    }

    /// The number of the round in progress.
    fn round(&self) -> u64 {
        self.app.holds.waiting_on("main").expect("a round").0
    }

    fn receive(&mut self, event: LayoutEvent) {
        let mut display = RecordingDisplay::new();
        cranky_test_utils::block_on(self.app.handle_layout_events(event, &mut display));
        self.advance();
    }

    fn answer(&mut self, module: ModuleId) {
        let number = self.round();
        self.receive(LayoutEvent::Rendered {
            module_id: module,
            number,
        });
    }

    fn answer_both(&mut self) {
        self.answer(BAR);
        self.answer(CLOCK);
    }

    fn command(&mut self, verb: ScriptVerb) {
        let command = BarCommand::new(verb, "main".to_string(), None);
        let request = UiCommand::Bar {
            command,
            origin: BAR,
        };
        self.app
            .run_display_commands(vec![request], &mut RecordingDisplay::new());
        self.advance();
    }

    fn announced(&mut self) -> Vec<bool> {
        std::iter::from_fn(|| self.events.try_recv().ok())
            .map(|ControlEvent::BarVisibility { visible, .. }| visible)
            .collect()
    }
}

fn size_of(module: ModuleId) -> LayoutEvent {
    LayoutEvent::ModuleSizeChanged {
        monitor_id: MonitorId::new("DP-1"),
        module_id: module,
        size: Size::new(10, 40),
        settled_width: None,
    }
}

/// A surface the config shows is first published hidden, every module of it is asked, and it is
/// shown once all of them answered.
#[test]
fn a_first_map_waits_for_every_module_of_the_surface() {
    let mut world = World::started("true");
    assert_eq!(world.visibility(), Visibility::Hidden);
    let number = world.round();
    assert_eq!(
        world.requests.each_ref().map(|asked| *asked.borrow()),
        [number; 2]
    );

    world.answer(BAR);
    assert_eq!(world.visibility(), Visibility::Hidden);
    world.answer(CLOCK);

    assert_eq!(world.visibility(), Visibility::Shown);
    assert!(world.app.holds.waiting_on("main").is_none());
}

/// A script's show publishes and announces nothing until the round is over.
#[test]
fn a_scripts_show_is_announced_at_release() {
    let mut world = World::started("false");

    world.command(ScriptVerb::Show);
    assert_eq!(world.visibility(), Visibility::Hidden);
    assert_eq!(world.announced(), Vec::<bool>::new());
    world.answer_both();

    assert_eq!(world.visibility(), Visibility::Shown);
    assert_eq!(world.announced(), vec![true]);
}

/// The client of a `bar show` is answered at once, and the surface is held all the same.
#[test]
fn a_control_show_replies_at_once_and_is_held() {
    let mut world = World::started("false");
    let (reply_tx, mut reply_rx) = oneshot::channel();
    let selector = BarSelector::new(vec!["main".to_string()], Vec::new());
    let command = ControlCommand::Bar(BarVerb::Show, selector);

    let request = ControlRequest::new(command, reply_tx);
    world
        .app
        .handle_control_request(request, &mut RecordingDisplay::new());
    world.advance();

    assert!(reply_rx.try_recv().expect("replied").is_ok());
    assert_eq!(world.visibility(), Visibility::Hidden);
    world.answer_both();
    assert_eq!(world.visibility(), Visibility::Shown);
}

/// A size reported in a round asks every module again; a round that changes nothing releases.
#[test]
fn a_size_report_causes_another_round() {
    let mut world = World::started("true");
    let first = world.round();

    world.receive(size_of(CLOCK));
    world.answer_both();

    assert!(world.round() > first);
    assert_eq!(world.visibility(), Visibility::Hidden);
    world.answer_both();
    assert_eq!(world.visibility(), Visibility::Shown);
}

/// Child bounds that moved ask again, and the same bounds sent once more do not.
#[test]
fn only_child_bounds_that_changed_cause_another_round() {
    let mut world = World::started("true");
    world.receive(clock_laid_out_on("DP-1", 0));
    world.answer_both();
    let second = world.round();

    world.receive(clock_laid_out_on("DP-1", 0));
    world.answer_both();

    assert_eq!(
        world.visibility(),
        Visibility::Shown,
        "round {second} was quiet"
    );
}

/// The answer to an older request does not count.
#[test]
fn an_answer_with_an_older_number_is_ignored() {
    let mut world = World::started("true");
    let old = world.round();
    world.receive(size_of(BAR));
    world.answer_both();

    world.receive(LayoutEvent::Rendered {
        module_id: BAR,
        number: old,
    });

    let waiting = world.app.holds.waiting_on("main").expect("a round").1;
    assert_eq!(waiting, vec![BAR, CLOCK]);
}

/// Past 250 ms the surface is shown as it is, and the warning names it and who did not answer.
#[test]
fn a_silent_module_holds_the_show_for_at_most_250_ms() {
    let mut world = World::started("true");
    world.answer(BAR);
    let logs = capture_logs(|| {
        let late = Instant::now() + Duration::from_millis(251);
        world.app.holds.set_clock(move || late);
        world.advance();
    });

    assert_eq!(world.visibility(), Visibility::Shown);
    let warning = logs
        .lines()
        .find(|line| line.trim_start().starts_with("WARN"));
    let warning = warning.unwrap_or_else(|| panic!("no warning in {logs:?}"));
    assert!(
        warning.contains("main") && warning.contains("clock"),
        "{warning}"
    );
    assert!(!warning.contains("\"bar\""), "{warning}");
    assert!(logs.contains("reason=\"timed out\""), "{logs}");
}

/// A hide, or a toggle, of a held surface cancels the show: nothing is published or announced,
/// and nothing more is asked.
#[test]
fn a_hide_or_a_toggle_cancels_a_held_show() {
    for verb in [ScriptVerb::Hide, ScriptVerb::Toggle] {
        let mut world = World::started("false");
        world.command(ScriptVerb::Show);

        let logs = capture_logs(|| world.command(verb));

        assert!(world.app.holds.waiting_on("main").is_none());
        assert_eq!(world.visibility(), Visibility::Hidden);
        assert_eq!(world.announced(), Vec::<bool>::new());
        assert!(logs.contains("reason=\"cancelled\""), "{logs}");
    }
}

/// A second show of a held surface changes nothing.
#[test]
fn a_second_show_joins_the_hold() {
    let mut world = World::started("false");
    world.command(ScriptVerb::Show);
    let number = world.round();

    world.command(ScriptVerb::Show);

    assert_eq!(world.round(), number);
}

/// The hold is logged with its surface, rounds and reason.
#[test]
fn a_released_hold_logs_its_rounds_and_reason() {
    let mut world = World::started("true");

    let logs = capture_logs(|| world.answer_both());

    let line = logs
        .lines()
        .find(|line| line.contains("show held"))
        .unwrap();
    for field in [
        "surface=\"main\"",
        "rounds=1",
        "reason=\"settled\"",
        "held_micros=",
    ] {
        assert!(line.contains(field), "{line}");
    }
}

/// A module lost in a round is not waited for, and the others are asked again.
#[test]
fn a_lost_module_is_not_awaited() {
    let mut world = World::started("true");
    let first = world.round();

    world
        .app
        .handle_module_panic(&ModulePanic::new(CLOCK, "boom".to_string()));
    world.answer(BAR);

    assert!(world.round() > first);
    assert_eq!(world.app.holds.waiting_on("main").unwrap().1, vec![BAR]);
    world.answer(BAR);
    assert_eq!(world.visibility(), Visibility::Shown);
}

/// A reloaded module's new actor is asked, not the one that is gone.
#[test]
fn a_module_reloaded_in_a_round_is_asked_again() {
    let mut world = World::started("true");
    let first = world.round();
    let deps = world.app.deps.clone();

    world
        .app
        .reload_module(&ModuleName::new("clock"), &deps)
        .unwrap();
    world.answer(BAR);

    assert!(world.round() > first);
}

/// A configuration reload makes every surface anew: one shown is hidden and held again.
#[test]
fn a_config_reload_holds_the_shown_surfaces_again() {
    let mut world = World::started("true");
    world.answer_both();

    let senders = [BAR, CLOCK].map(|id| (id, WatchLayoutSender::observed().0));
    world.app.registry.senders = HashMap::from(senders);
    world.app.handle_config_changed(config("true"));
    world.advance();

    assert_eq!(world.visibility(), Visibility::Hidden);
    assert!(!world.app.holds.is_empty());
}

/// A new output's surface is held like a first one.
#[test]
fn a_new_output_is_held() {
    let mut world = World::started("true");
    world.answer_both();

    let scales = ["DP-1", "DP-2"].map(|name| (MonitorId::new(name), Scale::new(1.0)));
    world
        .hub
        .monitor_scales_tx()
        .send(HashMap::from(scales))
        .unwrap();
    world.app.reconcile_bar_states();
    world.advance();

    let site = BarSite::new(BarName::main(), MonitorId::new("DP-2"));
    assert_eq!(
        world.hub.bars_rx().borrow()[&site].visibility(),
        Visibility::Hidden
    );
    assert_eq!(world.visibility(), Visibility::Shown);
}

/// A world whose show was asked 300 ms ago.
fn overdue() -> World {
    let mut world = World::new("true");
    let past = Instant::now()
        .checked_sub(Duration::from_millis(300))
        .unwrap();
    world.app.holds.set_clock(move || past);
    world.app.reconcile_bar_states();
    world.app.holds.set_clock(Instant::now);
    world
}

/// With no other wakeup, the run loop wakes at the deadline and shows the surface.
#[test]
fn the_run_loop_wakes_at_the_deadline() {
    cranky_test_utils::block_on(async {
        let mut world = overdue();
        let mut signals = SignalReceivers::new(&world.hub);
        let mut ports = LoopPorts {
            display: RecordingDisplay::new(),
            sni: RecordingSni::new(),
        };

        // The signals the hub had already changed wake the loop as well, in any order.
        let mut wakeup = Wakeup::DisplayEvents(Ok(()));
        while !matches!(wakeup, Wakeup::Deadline) {
            let next = world.app.next_wakeup(&mut ports.display, &mut signals);
            wakeup = next.await;
        }
        world.app.handle_wakeup(wakeup, &mut ports).await.unwrap();

        assert_eq!(world.visibility(), Visibility::Shown);
    });
}

/// A surface with a fixed size is shown at its first map as soon as it is published: nothing is
/// asked of its modules.
#[test]
fn a_fixed_surface_is_not_held_at_its_first_map() {
    let mut world = World::started_on(sized_config("true", "30"));

    assert_eq!(world.visibility(), Visibility::Shown);
    assert!(world.app.holds.is_empty());
    assert_eq!(
        world.requests.each_ref().map(|asked| *asked.borrow()),
        [0; 2]
    );
    assert_eq!(world.announced(), Vec::<bool>::new());
}

/// An automatic width is measured like an automatic height.
#[test]
fn a_surface_with_an_automatic_width_is_held_at_its_first_map() {
    let toml = "[surface.main]\nmodule = \"bar\"\nanchor = \"left\"\nwidth = \"auto\"\n";
    let dto = toml::from_str::<ConfigDto>(toml).unwrap();
    let world = World::started_on(dto.into_domain(&AnyFont).unwrap());

    assert_eq!(world.visibility(), Visibility::Hidden);
}

/// A show from hidden is held whatever sizes the surface.
#[test]
fn a_fixed_surface_shown_from_hidden_is_held() {
    let mut world = World::started_on(sized_config("false", "30"));

    world.command(ScriptVerb::Show);

    assert_eq!(world.visibility(), Visibility::Hidden);
    world.answer_both();
    assert_eq!(world.visibility(), Visibility::Shown);
}

/// A new output's surface with a fixed size is shown at once.
#[test]
fn a_fixed_surface_is_not_held_on_a_new_output() {
    let mut world = World::started_on(sized_config("true", "30"));
    let scales = ["DP-1", "DP-2"].map(|name| (MonitorId::new(name), Scale::new(1.0)));
    world
        .hub
        .monitor_scales_tx()
        .send(HashMap::from(scales))
        .unwrap();

    world.app.reconcile_bar_states();

    let site = BarSite::new(BarName::main(), MonitorId::new("DP-2"));
    assert_eq!(
        world.hub.bars_rx().borrow()[&site].visibility(),
        Visibility::Shown
    );
}

/// A reload leaves a fixed surface published shown, announces nothing, and still has the display
/// server read the states again for its new surface.
#[test]
fn a_config_reload_republishes_a_fixed_surface_without_holding_it() {
    let mut world = World::started_on(sized_config("true", "30"));
    let mut states = world.hub.bars_rx();
    states.borrow_and_update();

    world.app.handle_config_changed(sized_config("true", "30"));
    world.advance();

    assert_eq!(world.visibility(), Visibility::Shown);
    assert!(states.has_changed().unwrap());
    assert_eq!(world.announced(), Vec::<bool>::new());
}

fn later(start: Instant, millis: u64) -> Instant {
    start.checked_add(Duration::from_millis(millis)).unwrap()
}

fn waiting(height: u32) -> SurfaceWait {
    let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
    SurfaceWait::new(site, Some(Size::new(1920, height)))
}

impl World {
    /// A shown surface of a fixed size that the display server says waits for `height`.
    fn resizing(height: u32) -> Self {
        let mut world = Self::started_on(sized_config("true", "30"));
        world.report(height);
        world
    }

    fn report(&mut self, height: u32) {
        self.display.report_waiting(vec![waiting(height)]);
        self.advance();
    }

    fn releases(&self) -> usize {
        let calls = self.display.calls();
        let calls = calls.lock().unwrap();
        calls.iter().filter(|call| *call == "release main").count()
    }

    /// Moves the clock of the holds `millis` past `start`, and advances them.
    fn advance_at(&mut self, start: Instant, millis: u64) {
        let now = later(start, millis);
        self.app.holds.set_clock(move || now);
        self.advance();
    }
}

/// A resize is asked of every module and released once a round changed nothing.
#[test]
fn a_resize_is_released_once_every_module_answered_a_quiet_round() {
    let mut world = World::resizing(40);
    let number = world.round();
    assert_eq!(
        world.requests.each_ref().map(|asked| *asked.borrow()),
        [number; 2]
    );

    world.answer(BAR);
    assert_eq!(world.releases(), 0);
    world.answer(CLOCK);

    assert_eq!(world.releases(), 1);
    assert!(world.app.holds.is_empty());
    assert_eq!(world.visibility(), Visibility::Shown);
    assert_eq!(world.announced(), Vec::<bool>::new());
}

/// A size a child reports in the round of a resize asks every module again.
#[test]
fn a_size_report_causes_another_round_of_a_resize() {
    let mut world = World::resizing(40);
    let first = world.round();

    world.receive(size_of(CLOCK));
    world.answer_both();

    assert!(world.round() > first);
    assert_eq!(world.releases(), 0);
    world.answer_both();
    assert_eq!(world.releases(), 1);
}

/// Another size asked during a resize hold is another round, and the 250 ms run from the first.
#[test]
fn another_size_causes_another_round_and_leaves_the_deadline() {
    let start = Instant::now();
    let mut world = World::started_on(sized_config("true", "30"));
    world.app.holds.set_clock(move || start);
    world.report(40);
    let first = world.round();

    world.app.holds.set_clock(move || later(start, 200));
    world.report(50);
    world.answer_both();
    assert!(world.round() > first);
    assert_eq!(world.releases(), 0);

    let logs = capture_logs(|| world.advance_at(start, 251));

    assert_eq!(world.releases(), 1);
    assert!(logs.contains("reason=\"timed out\""), "{logs}");
}

/// A resize a module stays silent through goes out after 250 ms, naming the surface and it.
#[test]
fn a_silent_module_holds_a_resize_for_at_most_250_ms() {
    let start = Instant::now();
    let mut world = World::started_on(sized_config("true", "30"));
    world.app.holds.set_clock(move || start);
    world.report(40);
    world.answer(BAR);

    let logs = capture_logs(|| world.advance_at(start, 251));

    assert_eq!(world.releases(), 1);
    let warning = logs
        .lines()
        .find(|line| line.trim_start().starts_with("WARN"));
    let warning = warning.unwrap_or_else(|| panic!("no warning in {logs:?}"));
    for part in [
        "main",
        "clock",
        "Surface resized: its content did not settle",
    ] {
        assert!(warning.contains(part), "{warning}");
    }
    assert!(!warning.contains("\"bar\""), "{warning}");
}

/// A hide cancels a resize hold: nothing is released, and the wait the display server still
/// reports does not start another.
#[test]
fn a_hide_cancels_a_resize_hold() {
    let mut world = World::resizing(40);

    let logs = capture_logs(|| world.command(ScriptVerb::Hide));

    assert!(world.app.holds.is_empty());
    assert_eq!(world.releases(), 0);
    let line = logs.lines().find(|line| line.contains("resize held"));
    let line = line.unwrap_or_else(|| panic!("no hold logged in {logs:?}"));
    assert!(line.contains("reason=\"cancelled\""), "{line}");
}

/// With no module alive there is nothing to wait for, and the resize goes out at once.
#[test]
fn a_resize_with_no_module_alive_is_released_at_once() {
    let mut world = World::started_on(sized_config("true", "30"));
    for module in [BAR, CLOCK] {
        world
            .app
            .handle_module_panic(&ModulePanic::new(module, "boom".to_string()));
    }

    world.report(40);

    assert_eq!(world.releases(), 1);
}

/// A released resize is logged with its surface, rounds and reason.
#[test]
fn a_released_resize_logs_its_rounds_and_reason() {
    let mut world = World::resizing(40);

    let logs = capture_logs(|| world.answer_both());

    let line = logs.lines().find(|line| line.contains("resize held"));
    let line = line.unwrap_or_else(|| panic!("no hold logged in {logs:?}"));
    for field in [
        "surface=\"main\"",
        "rounds=1",
        "reason=\"settled\"",
        "held_micros=",
    ] {
        assert!(line.contains(field), "{line}");
    }
}
