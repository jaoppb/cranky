//! Which bars are shown on which outputs: planning what a `cranky bar` command changes, and
//! keeping the state map equal to the bars the config places on the outputs that exist.

use cranky_config::domain::{BarConfig, Config, Visibility, accepts_output};
use cranky_control::domain::{BarSelector, BarVerb, ErrorCode, ErrorReply};
use cranky_events::signals::{BarSite, BarState, BarStatesMap};
use cranky_primitives::{BarName, MonitorId};

/// What a bar command is planned against: the config that places the bars, the outputs that
/// exist, and what the bars are doing now.
pub(super) struct BarWorld<'a> {
    config: &'a Config,
    outputs: &'a [MonitorId],
    current: &'a BarStatesMap,
}

impl<'a> BarWorld<'a> {
    /// The world of `config`, the live `outputs` and the `current` states.
    pub(super) const fn new(
        config: &'a Config,
        outputs: &'a [MonitorId],
        current: &'a BarStatesMap,
    ) -> Self {
        Self {
            config,
            outputs,
            current,
        }
    }

    /// The states after `verb` is applied to the bars `selector` names, on its outputs.
    ///
    /// Nothing is returned changed when the selector names a bar the config lacks or an output
    /// that does not exist, so an error means nothing happens. A bar is never placed on an
    /// output its `monitors` exclude, so that pair is skipped.
    pub(super) fn plan(
        &self,
        verb: BarVerb,
        selector: &BarSelector,
    ) -> Result<BarStatesMap, ErrorReply> {
        let bars = self.selected_bars(selector.names())?;
        let outputs = self.selected_outputs(selector.monitors())?;
        let targets = Self::placements(&bars, &outputs);
        let visibility = self.visibility_after(verb, &targets);
        let mut planned = self.current.clone();
        for site in targets {
            planned.insert(site, BarState::new(visibility));
        }
        Ok(planned)
    }

    /// One entry per bar the config places on an existing output: the current state when there
    /// is one, otherwise the bar's configured visibility. Every other entry is dropped.
    pub(super) fn reconcile(&self) -> BarStatesMap {
        let bars: Vec<&BarConfig> = self.config.bars().iter().collect();
        let outputs = self.outputs.to_vec();
        Self::placements(&bars, &outputs)
            .into_iter()
            .map(|site| {
                let state = self.current.get(&site).copied();
                let configured = self.configured(&site);
                (site, state.unwrap_or_else(|| BarState::new(configured)))
            })
            .collect()
    }

    /// The names of the outputs the bar `name` is placed on; none when the config lacks it.
    pub(super) fn outputs_of(&self, name: &str) -> Vec<String> {
        let Ok(bar) = self.named_bar(name) else {
            return Vec::new();
        };
        let sites = placed_on(bar, self.outputs);
        let output = |site: &BarSite| site.output().as_str().to_owned();
        sites.iter().map(output).collect()
    }

    /// The bars `names` name; with no name, the bars configured to be shown.
    fn selected_bars(&self, names: &[String]) -> Result<Vec<&'a BarConfig>, ErrorReply> {
        if names.is_empty() {
            let shown = |bar: &&BarConfig| bar.visible() == Visibility::Shown;
            return Ok(self.config.bars().iter().filter(shown).collect());
        }
        names.iter().map(|name| self.named_bar(name)).collect()
    }

    /// The bar called `name`.
    fn named_bar(&self, name: &str) -> Result<&'a BarConfig, ErrorReply> {
        BarName::new(name)
            .ok()
            .and_then(|bar| self.config.bars().get(&bar))
            .ok_or_else(|| {
                ErrorReply::new(
                    ErrorCode::UnknownBar,
                    format!("no bar called {name:?} is configured"),
                )
            })
    }

    /// The outputs `monitors` name; with none, every output.
    fn selected_outputs(&self, monitors: &[String]) -> Result<Vec<MonitorId>, ErrorReply> {
        if monitors.is_empty() {
            return Ok(self.outputs.to_vec());
        }
        monitors
            .iter()
            .map(|name| self.named_output(name))
            .collect()
    }

    /// The output called `name`.
    fn named_output(&self, name: &str) -> Result<MonitorId, ErrorReply> {
        let known = self.outputs.iter().find(|output| output.as_str() == name);
        known.cloned().ok_or_else(|| unknown_output(name))
    }

    /// The sites where each of `bars` is placed among `outputs`.
    fn placements(bars: &[&BarConfig], outputs: &[MonitorId]) -> Vec<BarSite> {
        bars.iter()
            .flat_map(|bar| placed_on(bar, outputs))
            .collect()
    }

    /// The visibility every target gets from `verb`; a toggle shows them all when any is hidden.
    fn visibility_after(&self, verb: BarVerb, targets: &[BarSite]) -> Visibility {
        match verb {
            BarVerb::Hide => Visibility::Hidden,
            BarVerb::Show => Visibility::Shown,
            BarVerb::Toggle => self.toggled(targets),
        }
    }

    /// Shown when any of `targets` is hidden, otherwise hidden, so a toggle over bars in mixed
    /// states brings them all up.
    fn toggled(&self, targets: &[BarSite]) -> Visibility {
        let hidden = |site: &BarSite| self.visibility_of(site) == Visibility::Hidden;
        if targets.iter().any(hidden) {
            Visibility::Shown
        } else {
            Visibility::Hidden
        }
    }

    /// What the bar at `site` is doing now, else what its config says.
    fn visibility_of(&self, site: &BarSite) -> Visibility {
        self.current
            .get(site)
            .map_or_else(|| self.configured(site), BarState::visibility)
    }

    /// The visibility the config gives the bar at `site`.
    fn configured(&self, site: &BarSite) -> Visibility {
        self.config
            .bars()
            .get(site.bar())
            .map_or_default(BarConfig::visible)
    }
}

/// The sites `bar` has among `outputs`: those its `monitors` accept.
fn placed_on(bar: &BarConfig, outputs: &[MonitorId]) -> Vec<BarSite> {
    let accepted = |output: &&MonitorId| accepts_output(bar.monitors(), output.as_str());
    let site = |output: &MonitorId| BarSite::new(bar.name().clone(), output.clone());
    outputs.iter().filter(accepted).map(site).collect()
}

/// The error for an output `name` the bar does not know.
fn unknown_output(name: &str) -> ErrorReply {
    ErrorReply::new(
        ErrorCode::UnknownMonitor,
        format!("no output called {name:?} is known"),
    )
}
