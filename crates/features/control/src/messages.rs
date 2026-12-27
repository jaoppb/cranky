//! What a persistent connection carries beyond one command: the request `id` a reply echoes, the
//! subscription to events, and the event lines the bar pushes.
//!
//! A request may carry any JSON `id`, which its reply repeats; a client that sends several
//! requests on one connection matches replies by it (they also come in request order). An
//! `events.subscribe` request names the topics to hear about, and from its reply on the bar
//! writes lines such as
//! `{"event":"bar.visibility","data":{"bar":"main","output":"DP-1","visible":false}}`, which
//! are told apart from replies by their `event` key.
use crate::domain::{
    ControlCommand, ErrorCode, ErrorReply, Reply, command_of, parse_line, reply_value,
    request_value,
};
use serde_json::{Value, json};

/// The `cmd` of the request that subscribes the connection to events.
const SUBSCRIBE_CMD: &str = "events.subscribe";

/// What a request line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// A command for the bar.
    Command(ControlCommand),
    /// Events of these topics from now on; answered by the connection itself, not by the bar.
    Subscribe(Vec<Topic>),
}

/// A family of events a connection can subscribe to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// The deprecated spelling of [`Topic::Surface`], which sends `bar.visibility`.
    Bar,
    /// Surfaces shown and hidden, sent as `surface.visibility`.
    Surface,
}

impl Topic {
    /// The topic called `name`, if this version has it.
    fn named(name: &str) -> Option<Self> {
        [Self::Bar, Self::Surface]
            .into_iter()
            .find(|topic| topic.as_str() == name)
    }

    /// The topic as a subscription spells it, which also names the surface in its events.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Surface => "surface",
        }
    }
}

/// A request line decoded: the `id` it carried and what it asks for, or why it is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    id: Option<Value>,
    request: Result<Request, ErrorReply>,
}

impl Message {
    /// The `id` the request carried, when the line was JSON and had one.
    #[must_use]
    pub const fn id(&self) -> Option<&Value> {
        self.id.as_ref()
    }

    /// What the line asks for, or the error reply to send.
    #[must_use]
    pub const fn request(&self) -> &Result<Request, ErrorReply> {
        &self.request
    }
}

/// Decodes a request `line`, keeping its `id` even when the rest is refused.
#[must_use]
pub fn decode_message(line: &[u8]) -> Message {
    let value = match parse_line(line) {
        Ok(value) => value,
        Err(error) => {
            // A line that is not JSON has no id; one of another version still may.
            let id = serde_json::from_slice::<Value>(line)
                .ok()
                .and_then(|value| value.get("id").cloned());
            return Message {
                id,
                request: Err(error),
            };
        }
    };
    let id = value.get("id").cloned();
    let request = if value.get("cmd").and_then(Value::as_str) == Some(SUBSCRIBE_CMD) {
        subscription(&value).map(Request::Subscribe)
    } else {
        command_of(value).map(Request::Command)
    };
    Message { id, request }
}

/// The topics the subscription in `value` asks for, each once.
fn subscription(value: &Value) -> Result<Vec<Topic>, ErrorReply> {
    let bad = |message: &str| ErrorReply::new(ErrorCode::BadRequest, message);
    let named = value
        .get("args")
        .and_then(|args| args.get("topics"))
        .and_then(Value::as_array)
        .filter(|topics| !topics.is_empty())
        .ok_or_else(|| bad("events.subscribe needs a non-empty \"topics\" list"))?;
    let mut topics = Vec::new();
    for name in named {
        let topic = name.as_str().and_then(Topic::named).ok_or_else(|| {
            bad(&format!(
                "unknown topic {name}, this version has \"surface\" and \"bar\""
            ))
        })?;
        if !topics.contains(&topic) {
            topics.push(topic);
        }
    }
    Ok(topics)
}

/// The reply line for `reply` to a request that carried `id`, newline included.
#[must_use]
pub fn encode_reply_to(reply: &Reply, id: Option<&Value>) -> String {
    let mut value = reply_value(reply);
    if let (Some(id), Some(object)) = (id, value.as_object_mut()) {
        object.insert("id".to_owned(), id.clone());
    }
    format!("{value}\n")
}

/// The request line for `command` carrying `id`, newline included, for a client that keeps the
/// connection open and matches replies by it.
#[must_use]
pub fn encode_request_with_id(command: &ControlCommand, id: u64) -> String {
    let mut value = request_value(command);
    if let Some(object) = value.as_object_mut() {
        object.insert("id".to_owned(), json!(id));
    }
    format!("{value}\n")
}

/// The request line that subscribes the connection to `topics`, carrying `id`, newline included.
#[must_use]
pub fn encode_subscribe(topics: &[String], id: u64) -> String {
    let request = json!({
        "v": 1,
        "cmd": SUBSCRIBE_CMD,
        "args": { "topics": topics },
        "id": id,
    });
    format!("{request}\n")
}

/// Something that happened in the bar, which subscribed connections hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlEvent {
    /// A bar was shown or hidden on an output.
    BarVisibility {
        /// The bar's name.
        bar: String,
        /// The output the bar is on.
        output: String,
        /// Whether the bar is shown now.
        visible: bool,
    },
}

impl ControlEvent {
    /// The event `value` names, or `None` for an event this version does not know or whose data
    /// does not have the documented shape.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let topic = value.get("event")?.as_str()?.strip_suffix(".visibility")?;
        let topic = Topic::named(topic)?;
        let data = value.get("data")?;
        Some(Self::BarVisibility {
            bar: data.get(topic.as_str())?.as_str()?.to_owned(),
            output: data.get("output")?.as_str()?.to_owned(),
            visible: data.get("visible")?.as_bool()?,
        })
    }

    /// The event line a subscriber of `topic` reads, newline included.
    #[must_use]
    pub fn encode(&self, topic: Topic) -> String {
        let noun = topic.as_str();
        let value = match self {
            Self::BarVisibility {
                bar,
                output,
                visible,
            } => json!({
                "event": format!("{noun}.visibility"),
                "data": { noun: bar, "output": output, "visible": visible },
            }),
        };
        format!("{value}\n")
    }
}

/// An event line as a client received it: the text as the bar wrote it and, when this version
/// knows the event, what it says.
///
/// A newer bar may send events this version does not know; they stay readable through
/// [`Event::raw`], so a client can pass them on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    raw: String,
    known: Option<ControlEvent>,
}

impl Event {
    /// The line as the bar wrote it, without its newline.
    #[must_use]
    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// The event, or `None` when this version does not know it.
    #[must_use]
    pub const fn known(&self) -> Option<&ControlEvent> {
        self.known.as_ref()
    }
}

/// The event a `line` carries; `None` when the line is not an event (it has no `event` key).
#[must_use]
pub fn decode_event(line: &[u8]) -> Option<Event> {
    let value: Value = serde_json::from_slice(line).ok()?;
    value.get("event")?;
    Some(Event {
        raw: String::from_utf8_lossy(line).trim_end().to_owned(),
        known: ControlEvent::from_value(&value),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::Answer;

    fn decode(line: &str) -> Message {
        decode_message(line.as_bytes())
    }

    #[test]
    fn test_the_id_of_any_json_type_is_kept() {
        for id in [json!(7), json!("a"), json!(null), json!({"k": [1]})] {
            let line = json!({"v": 1, "cmd": "module.instances", "id": id}).to_string();
            let message = decode(&line);
            assert_eq!(message.id(), Some(&id), "{line}");
            assert_eq!(
                message.request(),
                &Ok(Request::Command(ControlCommand::ModuleInstances))
            );
        }
    }

    #[test]
    fn test_a_request_without_an_id_has_none() {
        assert_eq!(decode(r#"{"v":1,"cmd":"module.instances"}"#).id(), None);
    }

    #[test]
    fn test_a_refused_request_still_keeps_its_id() {
        for line in [
            r#"{"v":9,"cmd":"module.instances","id":3}"#,
            r#"{"v":1,"cmd":"drawer.hide","id":3}"#,
        ] {
            let message = decode(line);
            assert_eq!(message.id(), Some(&json!(3)), "{line}");
            assert!(message.request().is_err(), "{line}");
        }
    }

    #[test]
    fn test_text_that_is_not_json_has_no_id() {
        let message = decode("garbage");
        assert_eq!(message.id(), None);
        assert_eq!(
            message.request().as_ref().unwrap_err().code(),
            "bad_request"
        );
    }

    #[test]
    fn test_subscribing_to_the_bar_topic_is_a_subscription() {
        let message = decode(r#"{"v":1,"cmd":"events.subscribe","args":{"topics":["bar"]}}"#);
        assert_eq!(message.request(), &Ok(Request::Subscribe(vec![Topic::Bar])));
    }

    #[test]
    fn test_each_topic_is_subscribed_once_in_the_order_asked() {
        let message = decode(
            r#"{"v":1,"cmd":"events.subscribe","args":{"topics":["surface","bar","surface"]}}"#,
        );
        let asked = vec![Topic::Surface, Topic::Bar];
        assert_eq!(message.request(), &Ok(Request::Subscribe(asked)));
    }

    #[test]
    fn test_a_subscription_needs_known_topics() {
        for line in [
            r#"{"v":1,"cmd":"events.subscribe"}"#,
            r#"{"v":1,"cmd":"events.subscribe","args":{"topics":[]}}"#,
            r#"{"v":1,"cmd":"events.subscribe","args":{"topics":["bar","clock"]}}"#,
            r#"{"v":1,"cmd":"events.subscribe","args":{"topics":"bar"}}"#,
        ] {
            let message = decode(line);
            assert_eq!(
                message.request().as_ref().unwrap_err().code(),
                "bad_request",
                "{line}"
            );
        }
    }

    #[test]
    fn test_a_reply_echoes_the_id_beside_its_outcome() {
        let line = encode_reply_to(&Ok(Answer::Done), Some(&json!("x1")));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value, json!({"ok": true, "id": "x1"}));
        let error = Err(ErrorReply::new(ErrorCode::Busy, "later"));
        let value: Value = serde_json::from_str(&encode_reply_to(&error, Some(&json!(2)))).unwrap();
        assert_eq!(value["id"], json!(2));
        assert_eq!(value["ok"], json!(false));
    }

    #[test]
    fn test_a_reply_without_an_id_is_the_version_1_reply() {
        assert_eq!(encode_reply_to(&Ok(Answer::Done), None), "{\"ok\":true}\n");
    }

    #[test]
    fn test_the_bar_visibility_event_has_the_documented_shape() {
        let renamed = ControlEvent::BarVisibility {
            bar: "main".to_owned(),
            output: "DP-1".to_owned(),
            visible: true,
        };
        let line = renamed.encode(Topic::Surface);
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            value,
            json!({"event": "surface.visibility",
                   "data": {"surface": "main", "output": "DP-1", "visible": true}})
        );
        assert_eq!(ControlEvent::from_value(&value), Some(renamed));

        let event = ControlEvent::BarVisibility {
            bar: "main".to_owned(),
            output: "DP-1".to_owned(),
            visible: false,
        };
        let value: Value = serde_json::from_str(&event.encode(Topic::Bar)).unwrap();
        assert_eq!(
            value,
            json!({"event": "bar.visibility",
                   "data": {"bar": "main", "output": "DP-1", "visible": false}})
        );
        assert!(event.encode(Topic::Bar).ends_with('\n'));
    }

    #[test]
    fn test_an_encoded_event_decodes_back_to_itself() {
        let event = ControlEvent::BarVisibility {
            bar: "main".to_owned(),
            output: "DP-1".to_owned(),
            visible: true,
        };
        let decoded = decode_event(event.encode(Topic::Bar).as_bytes()).unwrap();
        assert_eq!(decoded.known(), Some(&event));
        assert_eq!(decoded.raw(), event.encode(Topic::Bar).trim_end());
    }

    #[test]
    fn test_an_event_this_version_lacks_is_kept_raw() {
        for line in [
            r#"{"event":"clock.tick","data":{}}"#,
            r#"{"event":"bar.visibility","data":{"bar":"main"}}"#,
        ] {
            let decoded = decode_event(line.as_bytes()).unwrap();
            assert_eq!(decoded.known(), None, "{line}");
            assert_eq!(decoded.raw(), line);
        }
    }

    #[test]
    fn test_a_reply_is_not_an_event() {
        assert_eq!(decode_event(br#"{"ok":true,"id":1}"#), None);
        assert_eq!(decode_event(b"garbage"), None);
    }

    #[test]
    fn test_a_request_with_an_id_is_still_a_request_the_bar_reads() {
        let line = encode_request_with_id(&ControlCommand::ModuleInstances, 7);
        let message = decode(&line);
        assert_eq!(message.id(), Some(&json!(7)));
        assert_eq!(
            message.request(),
            &Ok(Request::Command(ControlCommand::ModuleInstances))
        );
    }

    #[test]
    fn test_the_subscribe_line_is_a_subscription_the_bar_reads() {
        let line = encode_subscribe(&["bar".to_owned()], 3);
        let message = decode(&line);
        assert_eq!(message.id(), Some(&json!(3)));
        assert_eq!(message.request(), &Ok(Request::Subscribe(vec![Topic::Bar])));
    }
}
