//! The store on a thread of its own, reached through the hub alone.
use super::*;
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use std::sync::Arc;
use std::sync::mpsc;

/// Owns `store` as the notification service will: applies each request and publishes the state.
async fn serve(mut store: Store, hub: Arc<SignalHub>, ready: mpsc::Sender<()>) {
    let mut requests = hub.notification_requests().borrow().await;
    ready.send(()).unwrap();
    for _ in 0..2 {
        let request = requests.recv().await.unwrap();
        store.apply(request);
        hub.notifications_tx()
            .send(store.state(Service::Available))
            .unwrap();
    }
    drop(requests);
}

#[test]
fn test_requests_and_states_cross_threads_to_a_store() {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let mut bench = Bench::new();
    let id = bench.send(note("a"));
    let mut states = hub.notifications_rx();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (store, theirs) = (bench.store, Arc::clone(&hub));
    let service = std::thread::spawn(move || {
        cranky_test_utils::block_on(serve(store, theirs, ready_tx));
    });
    ready_rx.recv().unwrap();
    hub.request_notifications(NotificationRequest::Dismiss(id));
    hub.request_notifications(NotificationRequest::ToggleDnd);
    cranky_test_utils::block_on(async {
        let answered = states.wait_for(|state| state.dnd() == DoNotDisturb::Active);
        let state = tokio::time::timeout(Duration::from_secs(5), answered)
            .await
            .expect("an answer in time")
            .expect("the hub is alive");
        assert_eq!(state.items(), []);
        drop(state);
    });
    service.join().unwrap();
}
