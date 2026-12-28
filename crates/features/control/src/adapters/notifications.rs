//! `cranky notifications`: handed to the notification service on the connection's own task, so
//! the bar's thread never waits for it, and answered when the service did it.
use crate::domain::{ErrorCode, ErrorReply, Reply};
use crate::instances::Answer;
use cranky_events::signals::SignalHub;
use cranky_events::state::notification_command::{
    Absence, NotificationAnswer, NotificationCommand, NotificationOrder,
};
use std::time::Duration;
use tokio::sync::oneshot;

/// How long the service gets to answer; shorter than a client waits, so the client hears why.
const ANSWER_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_millis(200)
} else {
    Duration::from_secs(3)
};

/// Orders `command` of the service that borrows the orders of `hub` and waits for its answer.
pub(super) async fn ask(hub: &SignalHub, command: NotificationCommand) -> Reply {
    let (answer_tx, answer_rx) = oneshot::channel();
    hub.order_notifications(NotificationOrder::new(command, answer_tx));
    answered(hub, answer_rx).await
}

/// The reply to an order given to the service of `hub`, waited for on `answer_rx` for only so
/// long; a dropped order says why no service took it.
///
/// # Errors
///
/// The refusal to send the client: the service did not do it, or did not answer.
pub async fn answered(hub: &SignalHub, answer_rx: oneshot::Receiver<NotificationAnswer>) -> Reply {
    match tokio::time::timeout(ANSWER_TIMEOUT, answer_rx).await {
        Ok(Ok(answer)) => reply_of(answer),
        Ok(Err(_dropped)) => Err(unavailable(nothing_runs(hub))),
        Err(_elapsed) => Err(ErrorReply::new(
            ErrorCode::Busy,
            "the notification service did not answer in time",
        )),
    }
}

/// Why no service took the order.
fn nothing_runs(hub: &SignalHub) -> &'static str {
    let reception = hub.config_rx().borrow().notifications().enabled();
    if bool::from(reception) {
        "the notification service is not running"
    } else {
        "[notifications] enabled is off"
    }
}

fn unavailable(reason: impl std::fmt::Display) -> ErrorReply {
    ErrorReply::new(
        ErrorCode::NotificationsUnavailable,
        format!("Cranky is not receiving notifications: {reason}"),
    )
}

/// The refusal of an action the entry does not have, which never names the key.
fn no_action(message: impl std::fmt::Display) -> ErrorReply {
    ErrorReply::new(ErrorCode::UnknownAction, message.to_string())
}

/// The reply that says what the service answered.
fn reply_of(answer: NotificationAnswer) -> Reply {
    match answer {
        NotificationAnswer::Done => Ok(Answer::Done),
        NotificationAnswer::Dnd(dnd) => Ok(Answer::Dnd(dnd)),
        NotificationAnswer::List(state) => Ok(Answer::Notifications(state)),
        NotificationAnswer::Unknown(id) => Err(ErrorReply::new(
            ErrorCode::UnknownNotification,
            format!("no open notification has the id {id}"),
        )),
        NotificationAnswer::NoAction(id) => Err(no_action(format_args!(
            "notification {id} has no such action"
        ))),
        NotificationAnswer::NoDefaultAction(id) => Err(no_action(format_args!(
            "notification {id} has no default action"
        ))),
        NotificationAnswer::Unavailable(Absence::HeldBy(owner)) => {
            Err(unavailable(format_args!("{owner} receives them")))
        }
        NotificationAnswer::Unavailable(Absence::NoName) => {
            Err(unavailable("it does not have the name on the session bus"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::Config;
    use cranky_events::signals::RequestLoan;
    use cranky_events::state::notifications::DoNotDisturb;
    use cranky_test_utils::block_on;

    /// Takes one order and answers it with `answer`, or keeps it past the wait when there is
    /// none.
    async fn serve_one(
        mut orders: RequestLoan<NotificationOrder>,
        answer: Option<NotificationAnswer>,
    ) {
        let order = orders.recv().await.expect("an order");
        let (command, answer_tx) = order.into_parts();
        assert_eq!(command, NotificationCommand::ToggleDnd);
        let Some(answer) = answer else {
            tokio::time::sleep(ANSWER_TIMEOUT.saturating_mul(2)).await;
            drop(answer_tx);
            return;
        };
        let _ = answer_tx.send(answer);
    }

    /// What a command is told by a service that answers as [`serve_one`] does.
    async fn told(answer: Option<NotificationAnswer>) -> Reply {
        let hub = SignalHub::new(Config::default());
        let service = tokio::spawn(serve_one(hub.notification_orders().borrow().await, answer));
        let reply = ask(&hub, NotificationCommand::ToggleDnd).await;
        service.await.expect("the service");
        reply
    }

    fn refusal(reply: Reply) -> (String, String) {
        let error = reply.expect_err("a refusal");
        (error.code().to_owned(), error.message().to_owned())
    }

    #[test]
    fn test_each_answer_becomes_its_reply() {
        block_on(async {
            let dnd = told(Some(NotificationAnswer::Dnd(DoNotDisturb::Active))).await;
            assert_eq!(dnd, Ok(Answer::Dnd(DoNotDisturb::Active)));
            let (code, message) = refusal(told(Some(NotificationAnswer::Unknown(7))).await);
            assert_eq!(code, "unknown_notification");
            assert!(message.contains('7'), "{message}");
            let held = Absence::HeldBy(":1.9 (pid 7, dunst)".to_owned());
            let (code, message) = refusal(told(Some(NotificationAnswer::Unavailable(held))).await);
            assert_eq!(code, "notifications_unavailable");
            assert!(
                message.contains(":1.9 (pid 7, dunst) receives them"),
                "{message}"
            );
        });
    }

    /// Fails unless `answer` is refused as an unknown action saying `said`.
    async fn refused_as(answer: NotificationAnswer, said: &str) {
        let (code, message) = refusal(told(Some(answer)).await);
        assert_eq!((code.as_str(), message.as_str()), ("unknown_action", said));
    }

    #[test]
    fn test_an_action_the_entry_lacks_is_refused_by_what_was_asked() {
        block_on(async {
            let lacking = NotificationAnswer::NoAction(7);
            refused_as(lacking, "notification 7 has no such action").await;
            let lacking = NotificationAnswer::NoDefaultAction(7);
            refused_as(lacking, "notification 7 has no default action").await;
        });
    }

    #[test]
    fn test_a_service_that_does_not_answer_is_waited_for_only_so_long() {
        let (code, message) = block_on(async { refusal(told(None).await) });
        assert_eq!(code, "busy");
        assert!(message.contains("did not answer in time"), "{message}");
    }

    #[test]
    fn test_with_no_service_the_reply_says_whether_it_is_switched_off() {
        for (table, reason) in [
            ("enabled = false", "enabled is off"),
            ("enabled = true", "is not running"),
        ] {
            let config = Config::default().with_notifications(toml::from_str(table).unwrap());
            let hub = SignalHub::new(config);
            let reply = block_on(ask(&hub, NotificationCommand::List));
            let (code, message) = refusal(reply);
            assert_eq!(code, "notifications_unavailable");
            assert!(message.contains(reason), "{message}");
        }
    }
}
