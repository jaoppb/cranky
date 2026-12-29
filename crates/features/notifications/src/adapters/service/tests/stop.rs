//! The goodbye, and a bus that does not take what it is told.
use cranky_test_utils::block_on;
use tokio::time::Instant;

use super::*;

#[test]
fn test_a_stop_closes_every_entry_releases_the_name_and_empties_the_state() {
    block_on(async {
        let Started {
            hub,
            session,
            stop,
            task,
            ..
        } = owning(Config::default()).await;
        hub.request_notifications(NotificationRequest::SetDnd(DoNotDisturb::Active));
        answered(session.arrive(note("a"))).await;
        answered(session.arrive(note("b"))).await;
        state_of(&hub, |state| state.items().len() == 2).await;
        stopped(stop, task).await;
        assert_eq!(told(&session), [(1, 1), (2, 1)]);
        assert_eq!(session.releases(), 1);
        let state = hub.notifications_rx().borrow().clone();
        assert_eq!(state.available(), Service::Unavailable);
        assert_eq!(state.items(), []);
        assert_eq!(state.dnd(), DoNotDisturb::Active);
        let lender = hub.notification_requests();
        let borrowing = tokio::time::timeout(Duration::from_millis(100), lender.borrow());
        assert!(borrowing.await.is_ok(), "the requests were not given back");
    });
}

#[test]
fn test_a_bus_that_does_not_answer_holds_a_stop_for_the_goodbye_limit_only() {
    block_on(async {
        let started = owning(Config::default()).await;
        started.arrive(note("a")).await;
        started.holding(1).await;
        started.session.answer(Answering::Never);
        let hub = Arc::clone(&started.hub);
        let since = Instant::now();
        started.stop().await;
        let took = since.elapsed();
        assert!(took >= Duration::from_millis(200), "{took:?}");
        assert!(took < Duration::from_millis(600), "{took:?}");
        assert_eq!(hub.notifications_rx().borrow().items(), []);
    });
}

#[test]
fn test_a_close_that_hangs_does_not_hold_back_a_stop() {
    block_on(async {
        let started = owning(Config::default()).await;
        let id = started.arrive(note("a")).await;
        started.holding(1).await;
        started.session.answer(Answering::Never);
        started.ask(NotificationRequest::Dismiss(id));
        tokio::time::sleep(Duration::from_millis(50)).await;
        started.stop().await;
    });
}

#[test]
fn test_a_close_that_fails_does_not_end_the_service() {
    block_on(async {
        let started = owning(Config::default()).await;
        let id = started.arrive(note("a")).await;
        started.holding(1).await;
        started.session.answer(Answering::Failing);
        started.ask(NotificationRequest::Dismiss(id));
        started.holding(0).await;
        started.arrive(note("b")).await;
        started.holding(1).await;
        assert_eq!(started.bus.connects().len(), 1);
        started.stop().await;
    });
}

#[test]
fn test_do_not_disturb_survives_from_one_service_to_the_next() {
    block_on(async {
        let first = owning(Config::default()).await;
        first.ask(NotificationRequest::SetDnd(DoNotDisturb::Active));
        first
            .until(|state| state.dnd() == DoNotDisturb::Active)
            .await;
        let saved = Arc::clone(&first.saved);
        first.stop().await;
        let second = start_keeping(Arc::new(SignalHub::new(Config::default())), saved);
        second.session.name(Ownership::Ours);
        second.until(available).await;
        let id = second.arrive(note("a")).await;
        let state = second.holding(1).await;
        assert_eq!(toast_of(&state, id), Some(Toast::Hidden));
        assert_eq!(state.dnd(), DoNotDisturb::Active);
        second.stop().await;
    });
}
