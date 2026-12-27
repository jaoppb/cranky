//! What is still to be told to the bus, in the order it happened.
use std::collections::VecDeque;

use cranky_events::state::notifications::Invocation;

use super::link::Link;
use crate::domain::close::Close;

/// One thing to tell the bus.
#[derive(Debug, Clone)]
pub(super) enum Notice {
    /// An action of a notification ran.
    Invoked(Invocation),
    /// A notification closed.
    Closed(Close),
}

/// The notices the bus was not told yet.
#[derive(Debug, Default)]
pub(super) struct Outbox {
    queued: VecDeque<Notice>,
}

impl Outbox {
    pub(super) fn push(&mut self, notice: Notice) {
        self.queued.push_back(notice);
    }

    pub(super) fn extend(&mut self, notices: impl Iterator<Item = Notice>) {
        self.queued.extend(notices);
    }

    /// Forgets what is queued, which the bus will never be told.
    pub(super) fn clear(&mut self) {
        self.queued.clear();
    }

    /// Tells `link` what is queued; a notice leaves the queue only once sent, so a stop loses
    /// none.
    pub(super) async fn send(&mut self, link: &mut Link) {
        while let Some(notice) = self.queued.front() {
            match notice {
                Notice::Invoked(invocation) => link.invoked(invocation).await,
                Notice::Closed(close) => link.closed(*close).await,
            }
            self.queued.pop_front();
        }
    }
}
