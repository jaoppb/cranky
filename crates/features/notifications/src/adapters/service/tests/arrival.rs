//! What arrivals, close requests, requests of modules, timers and the configuration do.
use cranky_test_utils::block_on;
use tokio::time::Instant;

use super::*;

#[test]
fn test_an_arrival_is_listed_and_the_service_is_available_once_it_has_the_name() {
    block_on(async {
        let started = start(Config::default());
        assert_eq!(started.arrive(note("a")).await, 1);
        let state = started.holding(1).await;
        assert_eq!(state.available(), Service::Unavailable);
        started.session.name(Ownership::Ours);
        let state = started.until(available).await;
        assert_eq!(ids(&state), [1]);
        started.stop().await;
    });
}

#[test]
fn test_the_answer_does_not_wait_for_the_publishing() {
    block_on(async {
        let started = owning(Config::default()).await;
        started.arrive(note("a")).await;
        started.holding(1).await;
        assert_eq!(started.arrive(note("b")).await, 2);
        assert_eq!(started.hub.notifications_rx().borrow().items().len(), 1);
        started.holding(2).await;
        started.stop().await;
    });
}

#[test]
fn test_a_replacement_and_a_repeat_keep_one_entry() {
    block_on(async {
        let started = owning(Config::default()).await;
        let id = started.arrive(note("a")).await;
        assert_eq!(started.arrive(note("b").with_replaces_id(id)).await, id);
        assert_eq!(started.arrive(note("b")).await, id);
        let state = started
            .until(|state| state.items().first().is_some_and(|item| item.count() == 2))
            .await;
        assert_eq!(ids(&state), [id]);
        assert_eq!(state.items()[0].summary(), "b");
        started.stop().await;
    });
}

#[test]
fn test_the_same_tag_of_one_app_keeps_one_entry_with_the_second_text() {
    block_on(async {
        let started = owning(Config::default()).await;
        let tagged = |summary| note(summary).with_tag("volume".to_owned());
        let id = started.arrive(tagged("10%")).await;
        assert_eq!(started.arrive(tagged("20%")).await, id);
        let state = started
            .until(|state| state.items().iter().any(|item| item.summary() == "20%"))
            .await;
        assert_eq!(ids(&state), [id]);
        started.stop().await;
    });
}

#[test]
fn test_a_close_of_an_open_id_is_found_told_with_reason_3_and_leaves_the_list() {
    block_on(async {
        let started = owning(Config::default()).await;
        let id = started.arrive(note("a")).await;
        started.holding(1).await;
        let answer = answered(started.session.ask_close(id)).await;
        assert_eq!(answer, CloseAnswer::Found);
        started.holding(0).await;
        assert_eq!(told(&started.session), [(id, 3)]);
        let answer = answered(started.session.ask_close(id)).await;
        assert_eq!(answer, CloseAnswer::NotFound);
        started.arrive(note("b")).await;
        started.holding(1).await;
        assert_eq!(told(&started.session), [(id, 3)]);
        started.stop().await;
    });
}

#[test]
fn test_dismiss_and_clear_close_with_reason_2() {
    block_on(async {
        let started = owning(Config::default()).await;
        for summary in ["a", "b", "c"] {
            started.arrive(note(summary)).await;
        }
        started.holding(3).await;
        started.ask(NotificationRequest::Dismiss(2));
        assert_eq!(ids(&started.holding(2).await), [3, 1]);
        assert_eq!(told(&started.session), [(2, 2)]);
        started.ask(NotificationRequest::Clear);
        started.holding(0).await;
        assert_eq!(told(&started.session), [(2, 2), (1, 2), (3, 2)]);
        started.stop().await;
    });
}

#[test]
fn test_do_not_disturb_and_mark_read_change_the_state_and_close_nothing() {
    block_on(async {
        let started = owning(Config::default()).await;
        started.arrive(note("a")).await;
        started.until(|state| state.unread() == 1).await;
        started.ask(NotificationRequest::SetDnd(DoNotDisturb::Active));
        started
            .until(|state| state.dnd() == DoNotDisturb::Active)
            .await;
        started.ask(NotificationRequest::ToggleDnd);
        started
            .until(|state| state.dnd() == DoNotDisturb::Inactive)
            .await;
        started.ask(NotificationRequest::MarkRead);
        started.until(|state| state.unread() == 0).await;
        assert_eq!(told(&started.session), []);
        started.stop().await;
    });
}

#[test]
fn test_after_the_default_time_a_toast_hides_and_a_transient_entry_closes() {
    block_on(async {
        let started = owning(Config::default()).await;
        let sent = Instant::now();
        let kept = started.arrive(note("kept")).await;
        let passing = note("passing").with_lifetime(Lifetime::Transient);
        let passing = started.arrive(passing).await;
        let state = started.holding(2).await;
        assert_eq!(toast_of(&state, kept), Some(Toast::Shown));
        let state = started
            .until(|state| toast_of(state, kept) == Some(Toast::Hidden))
            .await;
        assert!(
            sent.elapsed() >= Duration::from_secs(5),
            "{:?}",
            sent.elapsed()
        );
        let state = if state.items().len() == 1 {
            state
        } else {
            started.holding(1).await
        };
        assert_eq!(ids(&state), [kept]);
        assert_eq!(told(&started.session), [(passing, 1)]);
        started.stop().await;
    });
}

#[test]
fn test_the_entry_the_limit_drops_is_closed_with_reason_1() {
    block_on(async {
        let started = owning(Config::default()).await;
        for number in 0..51 {
            started.arrive(note(&number.to_string())).await;
        }
        let state = started
            .until(|state| state.items().first().is_some_and(|item| item.id() == 51))
            .await;
        assert_eq!(state.items().len(), 50);
        assert_eq!(told(&started.session), [(1, 1)]);
        started.stop().await;
    });
}

#[test]
fn test_the_entry_a_tag_conflict_closes_is_told_with_reason_1() {
    block_on(async {
        let started = owning(Config::default()).await;
        let tagged = |summary| note(summary).with_tag("volume".to_owned());
        let first = started.arrive(tagged("10%")).await;
        let second = started.arrive(note("other")).await;
        started.holding(2).await;
        started.arrive(tagged("20%").with_replaces_id(second)).await;
        assert_eq!(ids(&started.holding(1).await), [second]);
        assert_eq!(told(&started.session), [(first, 1)]);
        started.stop().await;
    });
}

#[test]
fn test_a_new_timeout_applies_to_the_next_arrival_and_not_to_an_open_one() {
    block_on(async {
        let started = owning(Config::default()).await;
        let open = started.arrive(note("open")).await;
        let changed = config("timeout_ms = 1000");
        started.hub.config_tx().send(changed).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let next = started.arrive(note("next")).await;
        let state = started
            .until(|state| toast_of(state, next) == Some(Toast::Hidden))
            .await;
        assert_eq!(toast_of(&state, open), Some(Toast::Shown));
        started.stop().await;
    });
}
