use crate::adapters::signal_loop::{
    AttentionOverlayTipMenuSignals, Signal, StatusSignal, TitleIconStatusSignals, sni_events,
};
use crate::adapters::sni_event::SniEvent;
use tokio_stream::StreamExt;

/// A signal that fires once.
fn fired() -> Signal {
    Box::new(tokio_stream::iter([()]))
}

/// A signal that never fires.
fn silent() -> Signal {
    Box::new(tokio_stream::empty())
}

/// A status signal that never fires.
fn silent_status() -> StatusSignal {
    Box::new(tokio_stream::empty())
}

/// The first signal group with every signal silent, to fire one with struct update syntax.
fn quiet_head() -> TitleIconStatusSignals {
    TitleIconStatusSignals {
        title: silent(),
        icon: silent(),
        status: silent_status(),
        theme_path: silent(),
    }
}

/// The second signal group with every signal silent, to fire one with struct update syntax.
fn quiet_tail() -> AttentionOverlayTipMenuSignals {
    AttentionOverlayTipMenuSignals {
        attention_icon: silent(),
        overlay_icon: silent(),
        tool_tip: silent(),
        menu: silent(),
    }
}

/// The events the first group produces while the second stays silent.
fn head_events(head: TitleIconStatusSignals) -> Vec<SniEvent> {
    cranky_test_utils::block_on(sni_events(head, quiet_tail()).collect())
}

/// The events the second group produces while the first stays silent.
fn tail_events(tail: AttentionOverlayTipMenuSignals) -> Vec<SniEvent> {
    cranky_test_utils::block_on(sni_events(quiet_head(), tail).collect())
}

#[test]
fn the_title_signal_maps_to_the_title_event() {
    let head = TitleIconStatusSignals {
        title: fired(),
        ..quiet_head()
    };
    assert!(matches!(head_events(head).as_slice(), [SniEvent::Title]));
}

#[test]
fn the_icon_signal_maps_to_the_icon_event() {
    let head = TitleIconStatusSignals {
        icon: fired(),
        ..quiet_head()
    };
    assert!(matches!(head_events(head).as_slice(), [SniEvent::Icon]));
}

#[test]
fn the_theme_path_signal_maps_to_the_theme_path_event() {
    let head = TitleIconStatusSignals {
        theme_path: fired(),
        ..quiet_head()
    };
    assert!(matches!(
        head_events(head).as_slice(),
        [SniEvent::ThemePath]
    ));
}

#[test]
fn the_status_signal_carries_its_text_into_the_event() {
    let head = TitleIconStatusSignals {
        status: Box::new(tokio_stream::iter(["NeedsAttention".to_string()])),
        ..quiet_head()
    };
    let events = head_events(head);
    assert!(matches!(events.as_slice(), [SniEvent::Status(text)] if text == "NeedsAttention"));
}

#[test]
fn the_attention_icon_signal_maps_to_the_attention_icon_event() {
    let tail = AttentionOverlayTipMenuSignals {
        attention_icon: fired(),
        ..quiet_tail()
    };
    assert!(matches!(
        tail_events(tail).as_slice(),
        [SniEvent::AttentionIcon]
    ));
}

#[test]
fn the_overlay_icon_signal_maps_to_the_overlay_icon_event() {
    let tail = AttentionOverlayTipMenuSignals {
        overlay_icon: fired(),
        ..quiet_tail()
    };
    assert!(matches!(
        tail_events(tail).as_slice(),
        [SniEvent::OverlayIcon]
    ));
}

#[test]
fn the_tool_tip_signal_maps_to_the_tool_tip_event() {
    let tail = AttentionOverlayTipMenuSignals {
        tool_tip: fired(),
        ..quiet_tail()
    };
    assert!(matches!(tail_events(tail).as_slice(), [SniEvent::ToolTip]));
}

#[test]
fn the_menu_signal_maps_to_the_menu_event() {
    let tail = AttentionOverlayTipMenuSignals {
        menu: fired(),
        ..quiet_tail()
    };
    assert!(matches!(tail_events(tail).as_slice(), [SniEvent::Menu]));
}
