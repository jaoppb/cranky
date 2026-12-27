//! What the hub holds for the notification service: the state it publishes, and the two ways
//! of asking it, the requests of modules and the orders that wait for an answer.
use tokio::sync::watch;

use super::requests::Requests;
use crate::state::notification_command::NotificationOrder;
use crate::state::notifications::{NotificationRequest, NotificationsState};

#[derive(Debug)]
pub(super) struct NotificationChannels {
    pub(super) state: (
        watch::Sender<NotificationsState>,
        watch::Receiver<NotificationsState>,
    ),
    pub(super) requests: Requests<NotificationRequest>,
    pub(super) orders: Requests<NotificationOrder>,
}

impl NotificationChannels {
    /// An unavailable, empty state and two channels lent to nobody yet.
    pub(super) fn new() -> Self {
        Self {
            state: watch::channel(NotificationsState::default()),
            requests: Requests::new("notification"),
            orders: Requests::new("notification"),
        }
    }
}
