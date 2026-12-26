//! Tests for channel propagation and signal streams in `SignalHub`.

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use futures_util::{FutureExt, StreamExt};

    use crate::core::{PointerEvent, SurfaceKind};
    use crate::signals::SignalKind;
    use crate::signals::hub::SignalHub;
    use crate::signals::hyprland::HyprlandState;
    use crate::state::metrics::MetricsState;
    use crate::state::systray::SystrayState;
    use cranky_config::domain::Config;
    use cranky_dbus::domain::DBusState;
    use cranky_primitives::geometry::Scale;
    use cranky_primitives::{ModuleId, MonitorId};

    #[test]
    fn test_brightness_requests_reach_the_one_adapter_that_takes_them() {
        use crate::state::brightness::{BrightnessChange, BrightnessRequest};
        let hub = SignalHub::new(Config::default());
        hub.request_brightness(BrightnessRequest::new("eDP-1", BrightnessChange::Step(5)));
        let mut requests = hub.take_brightness_requests().expect("the first taker");
        assert!(hub.take_brightness_requests().is_none());
        let request = requests
            .try_recv()
            .expect("the request waits in the channel");
        assert_eq!(request.monitor(), "eDP-1");
        assert_eq!(request.change(), BrightnessChange::Step(5));
    }

    #[test]
    fn test_brightness_signal_wakes_on_a_change() {
        use crate::state::brightness::{BrightnessState, MonitorBrightness};
        let hub = SignalHub::new(Config::default());
        let mut stream = hub.signal_to_stream(SignalKind::Brightness);
        assert_eq!(
            stream.next().now_or_never(),
            Some(Some(SignalKind::Brightness))
        );
        assert!(stream.next().now_or_never().is_none());
        let monitors = [("eDP-1".to_string(), MonitorBrightness::new(50, "bl"))];
        let state = BrightnessState::new(monitors.into_iter().collect());
        hub.brightness_tx().send(state).unwrap();
        assert_eq!(
            stream.next().now_or_never(),
            Some(Some(SignalKind::Brightness))
        );
    }

    #[test]
    fn test_signal_hub_bars_propagation() {
        use crate::signals::{BarSite, BarState};
        use cranky_config::domain::Visibility;
        use cranky_primitives::BarName;
        let hub = SignalHub::new(Config::default());
        let bars_rx = hub.bars_rx();
        assert!(bars_rx.borrow().is_empty());
        let site = BarSite::new(BarName::new("main").unwrap(), MonitorId::new("DP-1"));
        let state = BarState::new(Visibility::Hidden);
        hub.bars_tx()
            .send(HashMap::from([(site.clone(), state)]))
            .unwrap();
        assert!(bars_rx.has_changed().unwrap());
        assert_eq!(bars_rx.borrow().get(&site), Some(&state));
    }

    #[test]
    fn test_bar_state_with_visibility_changes_only_visibility() {
        use crate::signals::BarState;
        use cranky_config::domain::Visibility;
        let shown = BarState::new(Visibility::Shown);
        assert_eq!(shown.visibility(), Visibility::Shown);
        assert_eq!(
            shown.with_visibility(Visibility::Hidden),
            BarState::new(Visibility::Hidden)
        );
    }

    #[test]
    fn test_signal_hub_config_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let config_rx = hub.config_rx();
            let config_tx = hub.config_tx();

            let new_config = Config::default();
            config_tx.send(new_config).unwrap();

            assert!(config_rx.has_changed().unwrap());
        });
    }

    #[test]
    fn test_signal_hub_hyprland_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let hypr_rx = hub.hyprland_rx();
            let hypr_tx = hub.hyprland_tx();

            let new_state = HyprlandState::new(
                std::collections::BTreeMap::new(),
                std::collections::BTreeMap::new(),
                None,
            );
            hypr_tx.send(new_state).unwrap();

            assert!(hypr_rx.has_changed().unwrap());
        });
    }

    #[test]
    fn test_signal_hub_time_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let mut time_rx = hub.time_rx();
            let time_tx = hub.time_tx();

            time_tx.send(cranky_time::LocalTime::utc(0)).unwrap();

            assert!(time_rx.changed().await.is_ok());
        });
    }

    #[test]
    fn test_signal_hub_dbus_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let mut dbus_rx = hub.dbus_rx();
            hub.dbus_tx().send(DBusState::default()).unwrap();
            assert!(dbus_rx.changed().await.is_ok());
        });
    }

    #[test]
    fn test_signal_hub_systray_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let mut systray_rx = hub.systray_rx();
            hub.systray_tx().send(SystrayState::default()).unwrap();
            assert!(systray_rx.changed().await.is_ok());
        });
    }

    #[test]
    fn test_signal_hub_metrics_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let mut metrics_rx = hub.metrics_rx();
            hub.metrics_tx().send(MetricsState::default()).unwrap();
            assert!(metrics_rx.changed().await.is_ok());
        });
    }

    #[test]
    fn test_signal_hub_pointer_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let mut inbox = hub.pointer_router().register(ModuleId::new(1));
            let leave = PointerEvent::PointerLeave {
                surface: SurfaceKind::Bar,
            };
            let expected = (
                MonitorId::new("1"),
                crate::core::InteractionEvent::Pointer(leave),
            );
            hub.pointer_router()
                .send(ModuleId::new(1), expected.clone());
            assert_eq!(inbox.recv().await, Some(expected));
        });
    }

    #[test]
    fn test_signal_hub_subscribe_streams() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let subs = vec![
                SignalKind::Time,
                SignalKind::Systray,
                SignalKind::DBus,
                SignalKind::Time,
            ];
            let mut stream = hub.subscribe_streams(&subs);

            let first = stream.next().await;
            assert!(first.is_some());
            let second = stream.next().await;
            assert!(second.is_some());
            let third = stream.next().await;
            assert!(third.is_some());
            // The repeated `Time` subscribes once, so no fourth initial value is waiting.
            assert_eq!(stream.next().now_or_never(), None);

            hub.time_tx().send(cranky_time::LocalTime::utc(0)).unwrap();
            let sig = stream.next().await;
            assert_eq!(sig, Some(SignalKind::Time));
        });
    }

    #[test]
    fn test_signal_to_stream_all_kinds() {
        cranky_test_utils::block_on(each_kind_streams_its_current_value_first());
    }

    /// Asserts that a fresh stream of every signal kind first yields that kind, for the value
    /// the hub already holds.
    async fn each_kind_streams_its_current_value_first() {
        let hub = SignalHub::new(Config::default());
        let kinds = [
            SignalKind::Time,
            SignalKind::Hyprland,
            SignalKind::DBus,
            SignalKind::Systray,
            SignalKind::Metrics,
            SignalKind::Mpris,
            SignalKind::Battery,
            SignalKind::Bars,
        ];

        for kind in kinds {
            let mut stream = hub.signal_to_stream(kind);
            let initial = stream.next().await;
            assert_eq!(initial, Some(kind));
        }
    }

    #[test]
    fn test_signal_hub_monitor_scales_propagation() {
        cranky_test_utils::block_on(async {
            let hub = SignalHub::new(Config::default());
            let mut scales_rx = hub.monitor_scales_rx();
            let scales_tx = hub.monitor_scales_tx();

            let mut map = HashMap::new();
            map.insert(MonitorId::new("DP-1"), Scale::new(2.0));
            scales_tx.send(map.clone()).unwrap();

            assert!(scales_rx.changed().await.is_ok());
            assert_eq!(
                scales_rx.borrow().get(&MonitorId::new("DP-1")),
                Some(&Scale::new(2.0))
            );
        });
    }

    #[test]
    fn test_notifications_signal_wakes_once_for_the_current_state_and_once_per_change() {
        use crate::state::notifications::{NotificationsState, Service};
        let hub = SignalHub::new(Config::default());
        let mut stream = hub.subscribe_streams(&[SignalKind::Notifications]);
        let woken = Some(Some(SignalKind::Notifications));
        assert_eq!(stream.next().now_or_never(), woken);
        assert!(stream.next().now_or_never().is_none());
        assert_eq!(
            *hub.notifications_rx().borrow(),
            NotificationsState::default()
        );
        let state = NotificationsState::new(Service::Available, Vec::new());
        hub.notifications_tx().send(state).unwrap();
        assert_eq!(stream.next().now_or_never(), woken);
        assert!(stream.next().now_or_never().is_none());
    }

    #[test]
    fn test_a_notification_request_arrives_only_when_made_during_a_loan() {
        use crate::state::notifications::NotificationRequest;
        let hub = SignalHub::new(Config::default());
        hub.request_notifications(NotificationRequest::Clear);
        let mut loan = hub.notification_requests().borrow().now_or_never().unwrap();
        hub.request_notifications(NotificationRequest::MarkRead);
        assert_eq!(
            loan.recv().now_or_never(),
            Some(Some(NotificationRequest::MarkRead))
        );
        assert!(loan.recv().now_or_never().is_none());
        drop(loan);
    }

    /// What a notification service does with one `ToggleDnd`, on a runtime of its own; `ready`
    /// hears that the requests are borrowed.
    fn answer_one_request(hub: &SignalHub, ready: &std::sync::mpsc::Sender<()>) {
        use crate::state::notifications::{DoNotDisturb, NotificationRequest, NotificationsState};
        cranky_test_utils::block_on(async {
            let mut requests = hub.notification_requests().borrow().await;
            ready.send(()).unwrap();
            let request = requests.recv().await.unwrap();
            assert_eq!(request, NotificationRequest::ToggleDnd);
            let answer = NotificationsState::default().with_dnd(DoNotDisturb::Active);
            hub.notifications_tx().send(answer).unwrap();
            drop(requests);
        });
    }

    #[test]
    fn test_notification_requests_and_state_cross_threads_through_the_hub_alone() {
        use crate::state::notifications::{DoNotDisturb, NotificationRequest};
        let hub = std::sync::Arc::new(SignalHub::new(Config::default()));
        let mut state = hub.notifications_rx();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let theirs = std::sync::Arc::clone(&hub);
        let service = std::thread::spawn(move || answer_one_request(&theirs, &ready_tx));
        ready_rx.recv().unwrap();
        hub.request_notifications(NotificationRequest::ToggleDnd);
        cranky_test_utils::block_on(async {
            let answered = state.wait_for(|state| state.dnd() == DoNotDisturb::Active);
            tokio::time::timeout(std::time::Duration::from_secs(5), answered)
                .await
                .expect("an answer in time")
                .expect("the hub is alive");
        });
        service.join().unwrap();
    }

    #[test]
    fn test_a_changed_notifications_table_reaches_a_config_subscriber() {
        use cranky_config::domain::{NotificationsConfig, Reception};
        let hub = SignalHub::new(Config::default());
        let mut config = hub.config_rx();
        assert!(!config.has_changed().unwrap());
        let table: NotificationsConfig =
            serde_json::from_value(serde_json::json!({"enabled": true})).unwrap();
        hub.config_tx()
            .send(Config::default().with_notifications(table))
            .unwrap();
        assert!(config.has_changed().unwrap());
        assert_eq!(
            config.borrow_and_update().notifications().enabled(),
            Reception::Enabled
        );
    }
}
