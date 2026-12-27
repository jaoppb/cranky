//! The name of the session's notification service changing hands.
use cranky_test_utils::{block_on, capture_logs};

use super::*;

fn dunst() -> Ownership {
    Ownership::HeldBy(Owner::new(
        ":1.9".to_owned(),
        Some(7),
        Some("dunst".to_owned()),
    ))
}

#[test]
fn test_another_owner_is_warned_about_once_and_ours_makes_the_service_available() {
    let logs = capture_logs(|| {
        block_on(async {
            let started = start(Config::default());
            started.session.name(dunst());
            started.session.name(dunst());
            started.arrive(note("a")).await;
            let state = started.holding(1).await;
            assert_eq!(state.available(), Service::Unavailable);
            started.session.name(Ownership::Ours);
            started.until(available).await;
            started.stop().await;
        });
    });
    let warnings = logs
        .lines()
        .filter(|line| line.contains("WARN") && line.contains(":1.9 (pid 7, dunst)"));
    assert_eq!(warnings.count(), 1, "{logs}");
}

#[test]
fn test_losing_the_name_keeps_the_list_and_tells_no_close() {
    block_on(async {
        let started = owning(config("timeout_ms = 1000")).await;
        let id = started.arrive(note("a")).await;
        started.holding(1).await;
        started.session.name(dunst());
        let state = started.until(unavailable).await;
        assert_eq!(ids(&state), [id]);
        started
            .until(|state| toast_of(state, id) == Some(Toast::Hidden))
            .await;
        started.ask(NotificationRequest::Dismiss(id));
        started.holding(0).await;
        started.session.name(Ownership::Ours);
        started.until(available).await;
        assert_eq!(told(&started.session), []);
        started.stop().await;
    });
}
