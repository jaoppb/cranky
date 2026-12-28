//! The orders of the command line, each answered once it is done.
use cranky_events::state::notification_command::{
    Absence, ActionOrder, NotificationAnswer, NotificationCommand, NotificationOrder,
};
use cranky_events::state::notifications::{DoNotDisturb, NotificationRequest, Service};

use super::Running;
use crate::domain::close::CloseReason;
use crate::ports::Ownership;

impl Running {
    /// Does what `order` asks and answers it. An order whose caller gave up waiting is left
    /// undone, so nothing happens long after it was asked for.
    pub(super) fn ordered(&mut self, order: NotificationOrder) {
        let (command, answer) = order.into_parts();
        if answer.is_closed() {
            return;
        }
        log_order(&command);
        let reply = self
            .absence()
            .map_or_else(|| self.carry_out(command), NotificationAnswer::Unavailable);
        let _ = answer.send(reply);
    }

    fn absence(&self) -> Option<Absence> {
        match &self.name {
            Some(Ownership::Ours) => None,
            Some(Ownership::HeldBy(owner)) => Some(Absence::HeldBy(owner.to_string())),
            None => Some(Absence::NoName),
        }
    }

    fn carry_out(&mut self, command: NotificationCommand) -> NotificationAnswer {
        match command {
            NotificationCommand::SetDnd(dnd) => self.switch(NotificationRequest::SetDnd(dnd)),
            NotificationCommand::ToggleDnd => self.switch(NotificationRequest::ToggleDnd),
            NotificationCommand::DndStatus => NotificationAnswer::Dnd(self.store.dnd()),
            NotificationCommand::Dismiss(None) => self.dismiss_newest(),
            NotificationCommand::Dismiss(Some(id)) => self.dismiss(id),
            NotificationCommand::Clear => {
                let closes = self.store.apply(NotificationRequest::Clear);
                self.queue(closes);
                NotificationAnswer::Done
            }
            NotificationCommand::List => {
                NotificationAnswer::List(self.store.state(Service::Available))
            }
            NotificationCommand::Invoke(order) => self.run_action(order),
        }
    }

    /// Runs the action `order` names; with no entry at all there is nothing to do.
    fn run_action(&mut self, order: ActionOrder) -> NotificationAnswer {
        let Some(id) = order.id().or_else(|| self.store.newest()) else {
            return NotificationAnswer::Done;
        };
        if !self.store.holds(id) {
            return NotificationAnswer::Unknown(id);
        }
        let refusal = match order.key() {
            Some(_) => NotificationAnswer::NoAction(id),
            None => NotificationAnswer::NoDefaultAction(id),
        };
        self.invoke(order.invocation(id))
            .map_or(refusal, |()| NotificationAnswer::Done)
    }

    /// Changes do not disturb as `request` says and answers with what it now is.
    fn switch(&mut self, request: NotificationRequest) -> NotificationAnswer {
        let closes = self.store.apply(request);
        self.queue(closes);
        let dnd: DoNotDisturb = self.store.dnd();
        NotificationAnswer::Dnd(dnd)
    }

    fn dismiss_newest(&mut self) -> NotificationAnswer {
        let Some(id) = self.store.newest() else {
            return NotificationAnswer::Done;
        };
        self.dismiss(id)
    }

    fn dismiss(&mut self, id: u32) -> NotificationAnswer {
        let Some(close) = self.store.close(id, CloseReason::Dismissed) else {
            return NotificationAnswer::Unknown(id);
        };
        self.queue(vec![close]);
        NotificationAnswer::Done
    }
}

/// Logs an order of the command line, which holds no notification text.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_order(command: &NotificationCommand) {
    tracing::debug!("Ordered to {command:?}");
}
