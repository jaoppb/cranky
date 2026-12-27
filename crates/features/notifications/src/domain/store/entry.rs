//! One notification in the list: what it says, and how its toast stands.
use super::super::incoming::{Incoming, Lifetime};
use super::super::moment::Moment;
use cranky_events::state::notifications::{DoNotDisturb, NotificationItem, Toast, Urgency};
use std::fmt;
use std::time::{Duration, Instant};

/// The bounds, in milliseconds, of a timeout an app asks for.
const TIMEOUT_BOUNDS: (u64, u64) = (1000, 60_000);

/// What decides how a toast shows.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rules {
    default_timeout: Duration,
    dnd: DoNotDisturb,
}

impl Rules {
    pub(super) const fn new(default_timeout: Duration) -> Self {
        Self {
            default_timeout,
            dnd: DoNotDisturb::Inactive,
        }
    }

    pub(super) const fn dnd(self) -> DoNotDisturb {
        self.dnd
    }

    pub(super) const fn set_dnd(&mut self, dnd: DoNotDisturb) {
        self.dnd = dnd;
    }

    pub(super) const fn set_default_timeout(&mut self, timeout: Duration) {
        self.default_timeout = timeout;
    }

    /// Whether a notification of `urgency` shows as a toast now.
    fn toast(self, urgency: Urgency) -> Toast {
        let held = self.dnd == DoNotDisturb::Active && urgency != Urgency::Critical;
        Toast::from(!held)
    }

    /// How long `content` is shown; `None` for one that stays until acted on.
    fn timeout(self, content: &Incoming) -> Option<Duration> {
        if content.urgency() == Urgency::Critical {
            return None;
        }
        let Ok(asked) = u64::try_from(content.expire_timeout()) else {
            return Some(self.default_timeout);
        };
        let (least, most) = TIMEOUT_BOUNDS;
        (asked != 0).then(|| Duration::from_millis(asked.clamp(least, most)))
    }
}

/// Whether a person saw an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    Read,
    Unread,
}

/// One entry of the store.
#[derive(Clone)]
pub(super) struct Entry {
    id: u32,
    content: Incoming,
    time: i64,
    count: u32,
    seen: Seen,
    toast: Toast,
    deadline: Option<Instant>,
}

impl Entry {
    /// The entry `id` for `content`, arrived at `moment`.
    pub(super) fn arrived(id: u32, content: Incoming, (moment, rules): (Moment, Rules)) -> Self {
        let mut entry = Self {
            id,
            content,
            time: moment.unix_seconds(),
            count: 1,
            seen: Seen::Unread,
            toast: Toast::Hidden,
            deadline: None,
        };
        entry.present(moment.instant(), rules);
        entry
    }

    /// Takes `content` in place of what it said, as one notification.
    pub(super) fn replace(&mut self, content: Incoming, arrival: (Moment, Rules)) {
        self.count = 1;
        self.renew(content, arrival);
    }

    /// Counts `content`, which says what it already says, once more.
    pub(super) fn repeat(&mut self, content: Incoming, arrival: (Moment, Rules)) {
        self.count = self.count.saturating_add(1);
        self.renew(content, arrival);
    }

    fn renew(&mut self, content: Incoming, (moment, rules): (Moment, Rules)) {
        self.content = content;
        self.time = moment.unix_seconds();
        self.seen = Seen::Unread;
        self.present(moment.instant(), rules);
    }

    /// Shows the toast again for a full time, do not disturb permitting.
    fn present(&mut self, now: Instant, rules: Rules) {
        self.toast = rules.toast(self.content.urgency());
        self.deadline = rules
            .timeout(&self.content)
            .and_then(|timeout| now.checked_add(timeout));
        self.forget_idle_deadline();
    }

    /// Hides the toast unless the entry is critical.
    pub(super) fn hold_back(&mut self) {
        if self.content.urgency() != Urgency::Critical {
            self.hide();
        }
    }

    fn hide(&mut self) {
        self.toast = Toast::Hidden;
        self.forget_idle_deadline();
    }

    /// Drops a deadline that would change nothing: no toast to hide and no entry to close.
    fn forget_idle_deadline(&mut self) {
        if self.toast == Toast::Hidden && self.content.lifetime() == Lifetime::Kept {
            self.deadline = None;
        }
    }

    /// Hides the toast when its time is up at `now`; `true` when the entry closes with it.
    pub(super) fn run_out(&mut self, now: Instant) -> bool {
        if self.deadline.is_none_or(|deadline| deadline > now) {
            return false;
        }
        self.deadline = None;
        self.toast = Toast::Hidden;
        self.content.lifetime() == Lifetime::Transient
    }

    pub(super) const fn mark_read(&mut self) {
        self.seen = Seen::Read;
    }

    pub(super) const fn id(&self) -> u32 {
        self.id
    }

    pub(super) const fn content(&self) -> &Incoming {
        &self.content
    }

    pub(super) const fn seen(&self) -> Seen {
        self.seen
    }

    pub(super) const fn toast(&self) -> Toast {
        self.toast
    }

    pub(super) const fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// The entry as it is published.
    pub(super) fn item(&self) -> NotificationItem {
        self.content
            .item(self.id, self.time)
            .with_toast(self.toast)
            .with_count(self.count)
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Entry")
            .field("id", &self.id)
            .field("content", &self.content)
            .field("time", &self.time)
            .field("count", &self.count)
            .field("seen", &self.seen)
            .field("toast", &self.toast)
            .field("deadline", &self.deadline)
            .finish_non_exhaustive()
    }
}
