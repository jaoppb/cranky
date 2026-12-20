//! The refreshes the event loop counts per signal, in the entry of its context.
use super::lifecycle::create_test_event_loop_and_channel;
use cranky_events::signals::SignalKind;

/// A refresh moves the count of the signals it was woken by and no other; one with no signal
/// moves none.
#[test]
fn a_refresh_moves_only_the_counts_of_the_signals_that_woke_it() {
    let (mut event_loop, _id, _display) = create_test_event_loop_and_channel();
    event_loop.refresh_port(&[SignalKind::Time]);
    event_loop.refresh_port(&[SignalKind::Time, SignalKind::Metrics]);
    event_loop.refresh_port(&[]);

    let refreshes = event_loop.ctx.stats().refreshes();
    assert_eq!(refreshes.get(&SignalKind::Time), Some(&2));
    assert_eq!(refreshes.get(&SignalKind::Metrics), Some(&1));
    assert_eq!(refreshes.len(), 2);
}
