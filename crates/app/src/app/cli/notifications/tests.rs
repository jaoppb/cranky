use super::*;
use crate::app::cli::Cli;
use cranky_control::domain::{
    ControlCommand, MAX_LINE_BYTES, MAX_LIST_REPLY_BYTES, decode_reply, encode_reply,
    encode_request,
};
use cranky_events::state::notifications::Service;
use cranky_notifications::domain::incoming::Incoming;
use cranky_notifications::domain::moment::Moment;
use cranky_notifications::domain::store::Store;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn parsed(line: &str) -> Command {
    let args = ["cranky", "notifications"]
        .into_iter()
        .chain(line.split(' '));
    Cli::try_parse_from(args).unwrap().command().clone()
}

/// The request line `line` sends.
fn sent(line: &str) -> Value {
    let Command::Notifications(command, _) = parsed(line) else {
        panic!("{line} is no notification command");
    };
    let request = encode_request(&ControlCommand::Notifications(command));
    serde_json::from_str(&request).unwrap()
}

#[test]
fn every_command_sends_its_own_control_message() {
    for (line, cmd) in [
        ("dnd on", "notifications.dnd_on"),
        ("dnd off", "notifications.dnd_off"),
        ("dnd toggle", "notifications.dnd_toggle"),
        ("dnd status", "notifications.dnd_status"),
        ("dismiss", "notifications.dismiss"),
        ("clear", "notifications.clear"),
        ("list", "notifications.list"),
    ] {
        assert_eq!(
            sent(line),
            json!({"v": 1, "cmd": cmd, "args": {}}),
            "{line}"
        );
    }
    assert_eq!(
        sent("dismiss 7"),
        json!({"v": 1, "cmd": "notifications.dismiss", "args": {"id": 7}})
    );
}

#[test]
fn invoke_sends_the_id_and_the_key_it_was_given() {
    for (line, args) in [
        ("invoke", json!({})),
        ("invoke 7", json!({"id": 7})),
        ("invoke 7 reply", json!({"id": 7, "key": "reply"})),
        ("invoke 7 default", json!({"id": 7, "key": "default"})),
    ] {
        let sent = sent(line);
        assert_eq!(sent["cmd"], "notifications.invoke", "{line}");
        assert_eq!(sent["args"], args, "{line}");
    }
}

#[test]
fn a_parsed_invoke_prints_no_key() {
    let printed = format!("{:?}", parsed("invoke 7 zebrakey"));
    assert!(!printed.contains("zebrakey"), "{printed}");
}

#[test]
fn only_list_takes_json() {
    let list = |format| Command::Notifications(NotificationCommand::List, format);
    assert_eq!(parsed("list"), list(Format::Text));
    assert_eq!(parsed("list --json"), list(Format::Json));
}

#[test]
fn an_id_that_is_no_id_is_a_usage_error() {
    for id in ["-1", "x", "4294967296"] {
        let args = ["cranky", "notifications", "dismiss", "--", id];
        let error = Cli::try_parse_from(args).unwrap_err();
        assert_eq!(error.exit_code(), 2, "{id}");
    }
}

#[test]
fn do_not_disturb_prints_on_or_off() {
    let printed = |dnd| render(&Answer::Dnd(dnd), Format::Text);
    assert_eq!(printed(DoNotDisturb::Active), "on\n");
    assert_eq!(printed(DoNotDisturb::Inactive), "off\n");
    assert_eq!(render(&Answer::Done, Format::Text), "");
}

fn state() -> Answer {
    let text = |app: &str, summary: &str| (app.to_owned(), summary.to_owned(), "body".to_owned());
    let items = vec![
        NotificationItem::new(12, text("mail", "Hi"), 5).with_count(3),
        NotificationItem::new(3, text("power", "Low battery"), 4).with_urgency(Urgency::Critical),
    ];
    Answer::Notifications(NotificationsState::new(Service::Available, items).with_unread(2))
}

#[test]
fn the_table_has_a_line_per_entry_and_leaves_the_bodies_out() {
    let expected = [
        "ID  APP    URGENCY   SUMMARY",
        "12  mail   normal    Hi (x3)",
        "3   power  critical  Low battery",
        "",
    ];
    assert_eq!(render(&state(), Format::Text), expected.join("\n"));
}

#[test]
fn an_empty_list_prints_the_header() {
    let empty = Answer::Notifications(NotificationsState::default());
    assert_eq!(render(&empty, Format::Text), "ID  APP  URGENCY  SUMMARY\n");
}

#[test]
fn json_is_the_state_object_with_every_item_in_full() {
    let value: Value = serde_json::from_str(&render(&state(), Format::Json)).unwrap();
    assert_eq!(value["available"], true);
    assert_eq!(value["dnd"], false);
    assert_eq!(value["unread"], 2);
    assert_eq!(value["items"][0]["body"], "body");
    assert_eq!(value["items"][1]["urgency"], "critical");
}

/// An entry with every text of it as long as the store keeps it, each character one that JSON
/// writes as two.
fn longest(number: u32) -> Incoming {
    let quotes = |bytes| "\"".repeat(bytes);
    let actions: Vec<String> = (0..16)
        .flat_map(|action| [format!("{action}{}", quotes(250)), quotes(256)])
        .collect();
    let summary = format!("{number}{}", quotes(256));
    let text = (quotes(256), summary, quotes(4096));
    Incoming::new((&text.0, &text.1, &text.2)).with_actions(actions)
}

#[test]
fn the_fullest_list_fits_the_reply_a_client_reads_for_it() {
    let mut store = Store::new(Duration::from_secs(5));
    for number in 0..50 {
        store.notify(longest(number), Moment::new(i64::MAX, Instant::now()));
    }
    let state = store.state(Service::Available);
    assert_eq!(state.items().len(), 50);
    assert_eq!(state.items()[0].actions().len(), 16);
    let line = encode_reply(&Ok(Answer::Notifications(state.clone())));
    assert!(line.len() > MAX_LINE_BYTES, "{}", line.len());
    assert!(line.len() <= MAX_LIST_REPLY_BYTES, "{}", line.len());
    let read = decode_reply(line.as_bytes());
    assert_eq!(read, Some(Ok(Answer::Notifications(state))));
}
