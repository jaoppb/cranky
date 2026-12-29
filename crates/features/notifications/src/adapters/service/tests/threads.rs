//! The service on a thread of its own, reached through the hub and the bus alone.
use cranky_store::adapters::MemoryStore;
use cranky_test_utils::block_on;

use super::*;

#[test]
fn test_the_service_runs_on_a_thread_of_its_own() {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let bus = FakeBus::default();
    let session = bus.accept();
    session.name(Ownership::Ours);
    let service = NotificationService::new(Box::new(bus), &hub, &MemoryStore::default());
    let (stop, stopped) = oneshot::channel::<()>();
    let thread = std::thread::spawn(move || {
        block_on(service.run(async move {
            let _ = stopped.await;
        }));
    });
    block_on(state_of(&hub, available));
    let id = block_on(answered(session.arrive(note("a"))));
    block_on(state_of(&hub, |state| state.items().len() == 1));
    hub.request_notifications(NotificationRequest::Dismiss(id));
    block_on(state_of(&hub, |state| state.items().is_empty()));
    stop.send(()).unwrap();
    thread.join().unwrap();
    assert_eq!(told(&session), [(id, 2)]);
}
