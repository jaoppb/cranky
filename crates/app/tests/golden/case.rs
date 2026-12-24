//! One case of the matrix: a module under fixed inputs, and what it is checked by.

use crate::support::Outcome;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_primitives::Edge;
use cranky_primitives::geometry::Size;

/// Publishes a case's fake signals on the hub and names the ones it published.
pub(crate) type Feed = fn(&SignalHub) -> Vec<SignalKind>;

/// Where a module is shown, which decides the size limit #551 applies to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Host {
    Bar,
    Popup,
    Panel,
}

/// What a row is checked by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Check {
    /// A reference image.
    Image,
    /// The module measures 0 by 0.
    DrawsNothing,
    /// Only the tree the script renders.
    TreeOnly,
}

/// What of the module's render is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    /// The module's own buffer.
    Module,
    /// The content of the popup the module has open.
    OpenPopup,
}

/// The orientation of the bar the module sits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Orientation {
    Horizontal,
    Vertical,
}

impl Orientation {
    /// Both orientations, horizontal first.
    pub(crate) const BOTH: [Self; 2] = [Self::Horizontal, Self::Vertical];

    /// The edge the bar is on: the top one, 40px high, or the left one, 40px wide.
    pub(crate) const fn edge(self) -> Edge {
        match self {
            Self::Horizontal => Edge::Top,
            Self::Vertical => Edge::Left,
        }
    }
}

/// The thickness of the bar of every case.
pub(crate) const BAR_SIZE: u32 = 40;

/// A module under fixed inputs. It gives one row per orientation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Case {
    module: &'static str,
    name: &'static str,
    host: Host,
    check: Check,
    content: Content,
    /// TOML merged over the embedded `config.toml`.
    overlay: &'static str,
    feed: Feed,
    calls: &'static [&'static str],
    host_width: Option<u32>,
}

impl Case {
    /// An image of the module `name.0` in its case `name.1`, shown in `host`.
    pub(crate) const fn new(name: (&'static str, &'static str), host: Host, feed: Feed) -> Self {
        Self {
            module: name.0,
            name: name.1,
            host,
            check: Check::Image,
            content: Content::Module,
            overlay: "",
            feed,
            calls: &[],
            host_width: None,
        }
    }

    /// This case with `overlay` merged over the default configuration.
    pub(crate) const fn over(mut self, overlay: &'static str) -> Self {
        self.overlay = overlay;
        self
    }

    /// This case calling the script functions `calls` before the render.
    pub(crate) const fn calling(mut self, calls: &'static [&'static str]) -> Self {
        self.calls = calls;
        self
    }

    /// This case in a host `width` pixels wide.
    pub(crate) const fn in_width(mut self, width: u32) -> Self {
        self.host_width = Some(width);
        self
    }

    /// This case drawing nothing.
    pub(crate) const fn empty(mut self) -> Self {
        self.check = Check::DrawsNothing;
        self
    }

    /// This case compared by its tree alone.
    pub(crate) const fn tree_only(mut self) -> Self {
        self.check = Check::TreeOnly;
        self
    }

    /// This case drawing the popup the module opens.
    pub(crate) const fn open_popup(mut self) -> Self {
        self.content = Content::OpenPopup;
        self
    }

    /// Fails a row that draws nothing without declaring it, or declares it and draws.
    pub(crate) fn declared(&self, size: Size) -> Outcome {
        let empty = size.width() == 0 || size.height() == 0;
        match (self.check, empty) {
            (Check::DrawsNothing, false) => Err(format!(
                "declares that it draws nothing and measures {}x{}",
                size.width(),
                size.height()
            )),
            (Check::Image, true) => Err("measures nothing and does not declare it".to_owned()),
            _ => Ok(()),
        }
    }

    pub(crate) const fn module(&self) -> &'static str {
        self.module
    }

    pub(crate) const fn name(&self) -> &'static str {
        self.name
    }

    pub(crate) const fn host(&self) -> Host {
        self.host
    }

    pub(crate) const fn check(&self) -> Check {
        self.check
    }

    pub(crate) const fn content(&self) -> Content {
        self.content
    }

    pub(crate) const fn overlay(&self) -> &'static str {
        self.overlay
    }

    pub(crate) const fn calls(&self) -> &'static [&'static str] {
        self.calls
    }

    pub(crate) const fn host_width(&self) -> Option<u32> {
        self.host_width
    }

    /// Publishes this case's signals on `hub`.
    pub(crate) fn publish(&self, hub: &SignalHub) -> Vec<SignalKind> {
        (self.feed)(hub)
    }

    /// The reference of this case in `orientation`, under the references folder. Popups and
    /// panels never read the bar's orientation, so both rows share one image.
    pub(crate) fn reference(&self, orientation: Orientation) -> String {
        let suffix = match (self.host, orientation) {
            (Host::Bar, Orientation::Vertical) => "-vertical",
            _ => "",
        };
        format!("{}/{}{suffix}.png", self.module, self.name)
    }

    /// The row of this case in `orientation`, as messages name it.
    pub(crate) fn row(&self, orientation: Orientation) -> String {
        format!("{} {} ({orientation:?})", self.module, self.name)
    }
}
