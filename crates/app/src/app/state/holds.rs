//! Shows held until their content is measured. A surface asked to be shown stays published as
//! hidden while every module of it renders and answers; rounds repeat until one changes nothing,
//! and only then is it published as shown, so "shown" keeps meaning "on screen". At a first map
//! only a surface sized by its content is held: measuring cannot change the size of another.

use super::CrankyApp;
use cranky_config::domain::{Config, Extent, Visibility};
use cranky_events::signals::{BarSite, BarState, BarStatesMap, SignalHub};
use cranky_primitives::{BarName, ModuleId, MonitorId};
use cranky_wayland::ports::DisplayServerPort;
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

/// How long a show waits for its modules before the surface is shown at its last known size.
pub(super) const HOLD_LIMIT: Duration = Duration::from_millis(250);

/// Where the holds read the time, which a test sets.
type Clock = Box<dyn Fn() -> Instant + Send + Sync>;

/// What a round has seen change so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Quiet,
    Changed,
}

/// One "render and answer" round of a hold.
#[derive(Debug)]
struct Round {
    number: u64,
    asked: HashSet<ModuleId>,
    awaiting: HashSet<ModuleId>,
    outcome: Outcome,
}

/// The held show of one surface.
#[derive(Debug)]
struct Hold {
    outputs: HashSet<MonitorId>,
    asked_at: Instant,
    rounds: u32,
    round: Option<Round>,
}

impl Hold {
    /// The sites of the surface `bar` this hold keeps hidden.
    fn sites<'a>(&'a self, bar: &'a BarName) -> impl Iterator<Item = BarSite> + 'a {
        let site = |output: &MonitorId| BarSite::new(bar.clone(), output.clone());
        self.outputs.iter().map(site)
    }

    /// Forgets the outputs `planned` no longer shows the surface `bar` on, and says whether
    /// any is left.
    fn keep_shown(&mut self, bar: &BarName, planned: &BarStatesMap) -> Left {
        self.outputs.retain(|output| {
            let site = BarSite::new(bar.clone(), output.clone());
            is_shown(planned.get(&site))
        });
        if self.outputs.is_empty() {
            Left::Nothing
        } else {
            Left::Outputs
        }
    }
}

/// Whether a hold still has an output to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    Outputs,
    Nothing,
}

fn is_shown(state: Option<&BarState>) -> bool {
    state.is_some_and(|state| state.visibility() == Visibility::Shown)
}

impl Round {
    /// Stops waiting for `modules`, those of them this round asked.
    fn give_up_on(&mut self, modules: &[ModuleId]) {
        for module in modules.iter().filter(|module| self.asked.contains(module)) {
            self.awaiting.remove(module);
            self.outcome = Outcome::Changed;
        }
    }
}

/// Why a hold ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Settled,
    TimedOut,
    Cancelled,
}

impl Ending {
    const fn reason(self) -> &'static str {
        match self {
            Self::Settled => "settled",
            Self::TimedOut => "timed out",
            Self::Cancelled => "cancelled",
        }
    }
}

/// What a hold needs next.
enum Step {
    Wait,
    Ask,
    Release(Ending),
}

/// The held shows, by surface.
pub(super) struct Holds {
    surfaces: BTreeMap<BarName, Hold>,
    /// The number of the last request made, so a module's newest request is always the highest.
    number: u64,
    /// The modules whose task panicked, which would never answer.
    gone: HashSet<ModuleId>,
    clock: Clock,
}

impl Default for Holds {
    fn default() -> Self {
        Self {
            surfaces: BTreeMap::new(),
            number: 0,
            gone: HashSet::new(),
            clock: Box::new(Instant::now),
        }
    }
}

impl Holds {
    /// `states` with every held site shown: what a command is planned against.
    pub(super) fn overlaid(&self, mut states: BarStatesMap) -> BarStatesMap {
        let held = self.surfaces.iter().flat_map(|(bar, hold)| hold.sites(bar));
        states.extend(held.map(|site| (site, BarState::new(Visibility::Shown))));
        states
    }

    /// Turns `planned` into what may be published now: a site that would go from hidden to shown
    /// is held and stays hidden, as is one published for the first time when `is_measured` says
    /// its content sizes it, and a held site planned hidden or gone is cancelled.
    pub(super) fn admit(
        &mut self,
        planned: &mut BarStatesMap,
        (published, is_measured): (&BarStatesMap, impl Fn(&BarSite) -> bool),
    ) {
        self.cancel_dropped(planned);
        let appearing: Vec<BarSite> = planned
            .iter()
            .filter(|(site, state)| is_shown(Some(state)) && !is_shown(published.get(site)))
            .filter(|(site, _)| published.contains_key(site) || is_measured(site))
            .map(|(site, _)| site.clone())
            .collect();
        for site in appearing {
            self.hold(&site);
            planned.insert(site, BarState::new(Visibility::Hidden));
        }
    }

    /// Cancels the held sites `planned` no longer shows.
    fn cancel_dropped(&mut self, planned: &BarStatesMap) {
        let now = (self.clock)();
        self.surfaces.retain(|bar, hold| {
            let left = hold.keep_shown(bar, planned);
            log_if_cancelled(bar, (hold, now), left);
            left == Left::Outputs
        });
    }

    /// Holds `site`, joining the hold its surface has.
    fn hold(&mut self, site: &BarSite) {
        let asked_at = (self.clock)();
        let hold = self
            .surfaces
            .entry(site.bar().clone())
            .or_insert_with(|| Hold {
                outputs: HashSet::new(),
                asked_at,
                rounds: 0,
                round: None,
            });
        hold.outputs.insert(site.output().clone());
    }

    /// Notes that something of the surface `bar` changed size or place in its round.
    pub(super) fn note_change(&mut self, bar: &BarName) {
        if let Some(round) = self.round_of(bar) {
            round.outcome = Outcome::Changed;
        }
    }

    fn round_of(&mut self, bar: &BarName) -> Option<&mut Round> {
        self.surfaces.get_mut(bar)?.round.as_mut()
    }

    /// Takes the answer of `module` to the request `number`; an older number is ignored.
    pub(super) fn answered(&mut self, module: ModuleId, number: u64) {
        let rounds = self
            .surfaces
            .values_mut()
            .filter_map(|hold| hold.round.as_mut());
        for round in rounds.filter(|round| round.number == number) {
            round.awaiting.remove(&module);
        }
    }

    /// Stops waiting for `module`, whose task panicked.
    pub(super) fn lose(&mut self, module: ModuleId) {
        self.gone.insert(module);
        self.replaced(&[module]);
    }

    /// Stops waiting for the actors `modules` had, which were replaced or lost: their rounds
    /// count as changed, so the ones alive are asked again.
    pub(super) fn replaced(&mut self, modules: &[ModuleId]) {
        let rounds = self
            .surfaces
            .values_mut()
            .filter_map(|hold| hold.round.as_mut());
        for round in rounds {
            round.give_up_on(modules);
        }
    }

    /// Forgets every round and every lost module, as when every module is spawned anew.
    pub(super) fn restart(&mut self) {
        self.gone.clear();
        for hold in self.surfaces.values_mut() {
            hold.round = None;
        }
    }

    /// When the first hold has to be released, if there is one.
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        let deadline = |hold: &Hold| hold.asked_at.checked_add(HOLD_LIMIT);
        self.surfaces.values().filter_map(deadline).min()
    }

    fn surfaces(&self) -> Vec<(BarName, HashSet<MonitorId>)> {
        self.surfaces
            .iter()
            .map(|(bar, hold)| (bar.clone(), hold.outputs.clone()))
            .collect()
    }

    /// What the hold of `bar` needs, its modules being `alive` now.
    fn step(&self, bar: &BarName, alive: &HashSet<ModuleId>) -> Step {
        let Some(hold) = self.surfaces.get(bar) else {
            return Step::Wait;
        };
        if (self.clock)().duration_since(hold.asked_at) >= HOLD_LIMIT {
            return Step::Release(Ending::TimedOut);
        }
        match &hold.round {
            Some(round) if !round.awaiting.is_empty() => Step::Wait,
            Some(round) if round.outcome == Outcome::Quiet && round.asked == *alive => {
                Step::Release(Ending::Settled)
            }
            _ if alive.is_empty() => Step::Release(Ending::Settled),
            _ => Step::Ask,
        }
    }

    /// Starts the next round of the hold of `bar` over `modules`, and returns its number.
    fn start_round(&mut self, bar: &BarName, modules: &HashSet<ModuleId>) -> u64 {
        self.number = self.number.saturating_add(1);
        if let Some(hold) = self.surfaces.get_mut(bar) {
            hold.rounds = hold.rounds.saturating_add(1);
            hold.round = Some(Round {
                number: self.number,
                asked: modules.clone(),
                awaiting: modules.clone(),
                outcome: Outcome::Quiet,
            });
        }
        self.number
    }

    /// Ends the hold of `bar`: the sites to show, and the modules that had not answered.
    fn end(&mut self, bar: &BarName, ending: Ending) -> (Vec<BarSite>, Vec<ModuleId>) {
        let now = (self.clock)();
        let Some(hold) = self.surfaces.remove(bar) else {
            return (Vec::new(), Vec::new());
        };
        log_hold_ended(bar, (&hold, now), ending);
        let silent = hold.round.iter().flat_map(|round| &round.awaiting);
        let silent = silent.copied().collect();
        (hold.sites(bar).collect(), silent)
    }
}

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Takes every held show as far as it can go now: asks its modules for a round, or publishes
    /// it as shown once a round changed nothing or its time is up.
    pub(super) fn advance_holds(&mut self, display: &mut impl DisplayServerPort) {
        let mut released = Vec::new();
        for (bar, outputs) in self.holds.surfaces() {
            released.extend(self.advance_hold(&bar, &outputs));
        }
        if !released.is_empty() {
            self.show_released(released, display);
        }
    }

    /// Takes the hold of `bar` a step further, and returns the sites to show when it ends.
    fn advance_hold(&mut self, bar: &BarName, outputs: &HashSet<MonitorId>) -> Vec<BarSite> {
        let alive = self.modules_of(bar, outputs);
        match self.holds.step(bar, &alive) {
            Step::Wait => Vec::new(),
            Step::Ask => {
                self.ask(bar, &alive);
                Vec::new()
            }
            Step::Release(ending) => self.end_hold(bar, ending),
        }
    }

    /// Asks `modules` of the surface `bar` to render and answer.
    fn ask(&mut self, bar: &BarName, modules: &HashSet<ModuleId>) {
        let number = self.holds.start_round(bar, modules);
        let asked = modules.iter().filter_map(|id| self.layout_senders.get(id));
        for sender in asked {
            sender.request_render(number);
        }
    }

    /// Ends the hold of `bar`, warning when its modules did not answer in time.
    fn end_hold(&mut self, bar: &BarName, ending: Ending) -> Vec<BarSite> {
        let (sites, silent) = self.holds.end(bar, ending);
        if ending == Ending::TimedOut {
            let names = self.read_model.module_names();
            let silent: Vec<&str> = silent
                .iter()
                .filter_map(|id| names.get(id))
                .map(cranky_primitives::ModuleName::as_str)
                .collect();
            log_timed_out(bar, &silent);
        }
        sites
    }

    /// Publishes `sites` as shown and lets the display server map them.
    fn show_released(&self, sites: Vec<BarSite>, display: &mut impl DisplayServerPort) {
        let mut states = self.hub().bars_rx().borrow().clone();
        for site in sites {
            states.insert(site, BarState::new(Visibility::Shown));
        }
        self.send_bar_states(states);
        let _ = display.dispatch_pending();
        let _ = display.flush();
    }

    /// The running modules of the surface `bar` as `outputs` run it: the root of each variant and
    /// everything embedded in it.
    fn modules_of(&self, bar: &BarName, outputs: &HashSet<MonitorId>) -> HashSet<ModuleId> {
        let Some(config) = self.read_model.config().bars().get(bar) else {
            return HashSet::new();
        };
        let variants: Vec<_> = outputs
            .iter()
            .map(|output| config.content_variant(output.as_str()))
            .collect();
        self.read_model
            .module_keys()
            .iter()
            .filter(|(_, key)| key.bar() == bar && variants.contains(key.variant()))
            .map(|(id, _)| *id)
            .filter(|id| self.layout_senders.contains_key(id) && !self.holds.gone.contains(id))
            .collect()
    }

    /// Holds again every surface published as shown that its content sizes, as when every
    /// surface is about to be mapped anew, and has the display server read the states again:
    /// it takes each new surface as hidden until it does.
    pub(super) fn hold_measured_surfaces(&mut self) {
        let states = self.hub().bars_rx().borrow().clone();
        let mut hidden = states.clone();
        let (config, hub) = (self.read_model.config(), self.deps.handles().hub());
        let measured = hidden
            .iter_mut()
            .filter(|(site, _)| is_measured((config, hub), site));
        for (_, state) in measured {
            *state = BarState::new(Visibility::Hidden);
        }
        let planned = self.holds.overlaid(states);
        self.send_bar_states(hidden);
        self.publish_bar_states(planned);
        self.hub().bars_tx().send_modify(|_| {});
    }
}

/// Whether the content of the surface at `site` sizes it: its width or height is `"auto"`
/// there, as the rules of `config` resolve it with the focus `hub` knows.
pub(super) fn is_measured((config, hub): (&Config, &SignalHub), site: &BarSite) -> bool {
    let output = site.output().as_str();
    let focus = hub.hyprland_rx().borrow().focus_of(output);
    config.bars().get(site.bar()).is_some_and(|bar| {
        let resolved = bar.resolve(output, focus);
        let extents = resolved.bar().placement().extents();
        [extents.width(), extents.height()].contains(&Extent::Auto)
    })
}

/// Logs that the hold of `bar` ended, how long it took, in how many rounds and why. Kept out of
/// line to keep its caller under `cognitive_complexity`.
fn log_hold_ended(bar: &BarName, (hold, now): (&Hold, Instant), ending: Ending) {
    tracing::debug!(
        surface = bar.as_str(),
        held_micros = now.duration_since(hold.asked_at).as_micros(),
        rounds = hold.rounds,
        reason = ending.reason(),
        "show held"
    );
}

/// Logs the hold of `bar` as cancelled when nothing of it is left. Kept out of line to keep its
/// caller under `excessive_nesting`.
fn log_if_cancelled(bar: &BarName, held: (&Hold, Instant), left: Left) {
    if left == Left::Nothing {
        log_hold_ended(bar, held, Ending::Cancelled);
    }
}

/// Warns that `bar` is shown at its last size because `modules` did not answer, or its sizes did
/// not settle when there are none. Kept out of line to keep its caller under
/// `cognitive_complexity`.
fn log_timed_out(bar: &BarName, modules: &[&str]) {
    tracing::warn!(
        surface = bar.as_str(),
        silent_modules = ?modules,
        "Surface shown at its last size: its content did not settle within 250 ms"
    );
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl Holds {
        /// Reads the time from `clock`.
        pub(in super::super) fn set_clock(
            &mut self,
            clock: impl Fn() -> Instant + Send + Sync + 'static,
        ) {
            self.clock = Box::new(clock);
        }

        /// Whether no show is held.
        pub(in super::super) fn is_empty(&self) -> bool {
            self.surfaces.is_empty()
        }

        /// The number of the round `bar` is in, and the modules it still waits for.
        pub(in super::super) fn waiting_on(&self, bar: &str) -> Option<(u64, Vec<ModuleId>)> {
            let bar = BarName::new(bar).ok()?;
            let round = self.surfaces.get(&bar)?.round.as_ref()?;
            let mut awaiting: Vec<ModuleId> = round.awaiting.iter().copied().collect();
            awaiting.sort_by_key(|id| id.value());
            Some((round.number, awaiting))
        }
    }
}
