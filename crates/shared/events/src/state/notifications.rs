//! The notifications of the session, as the notification service publishes them, and what can be
//! asked of it.
//!
//! The text of a notification is never written to a log, so the `Debug` of the types that hold
//! some prints its length only.
use serde::{Deserialize, Serialize};
use std::fmt;

pub use super::notification_request::{
    ActivationToken, DEFAULT_ACTION, Invocation, NotificationRequest,
};

/// Whether Cranky is receiving the notifications of the session; `bool` in scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "bool", from = "bool")]
pub enum Service {
    /// The service holds the name and receives notifications.
    Available,
    /// Nothing is received.
    #[default]
    Unavailable,
}
impl From<bool> for Service {
    fn from(available: bool) -> Self {
        if available {
            Self::Available
        } else {
            Self::Unavailable
        }
    }
}
impl From<Service> for bool {
    fn from(service: Service) -> Self {
        service == Service::Available
    }
}

/// Whether toasts are held back; `bool` in scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "bool", from = "bool")]
pub enum DoNotDisturb {
    /// Toasts are held back.
    Active,
    /// Toasts show.
    #[default]
    Inactive,
}
impl From<bool> for DoNotDisturb {
    fn from(active: bool) -> Self {
        if active { Self::Active } else { Self::Inactive }
    }
}
impl From<DoNotDisturb> for bool {
    fn from(dnd: DoNotDisturb) -> Self {
        dnd == DoNotDisturb::Active
    }
}

/// Whether a notification is showing as a toast now; `bool` in scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "bool", from = "bool")]
pub enum Toast {
    /// It is on screen as a toast.
    Shown,
    /// It is only in the list.
    #[default]
    Hidden,
}
impl From<bool> for Toast {
    fn from(shown: bool) -> Self {
        if shown { Self::Shown } else { Self::Hidden }
    }
}
impl From<Toast> for bool {
    fn from(toast: Toast) -> Self {
        toast == Toast::Shown
    }
}

/// How urgent the app says a notification is; a lower-case string in scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    /// Can wait.
    Low,
    /// What an app that says nothing gets.
    #[default]
    Normal,
    /// Must be seen.
    Critical,
}

/// Something the app offers to do about a notification.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationAction {
    key: String,
    label: String,
}

impl NotificationAction {
    /// The action the app knows as `key`, written `label` for a person.
    #[must_use]
    pub const fn new(key: String, label: String) -> Self {
        Self { key, label }
    }

    /// The app's name for the action; `default` is the one a click runs.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The label a person reads.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

impl fmt::Debug for NotificationAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NotificationAction")
            .field("key_bytes", &self.key.len())
            .field("label_bytes", &self.label.len())
            .finish_non_exhaustive()
    }
}

/// One entry of the list.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationItem {
    id: u32,
    app: String,
    summary: String,
    body: String,
    urgency: Urgency,
    time: i64,
    toast: Toast,
    actions: Vec<NotificationAction>,
    value: Option<u8>,
    count: u32,
    image: Option<String>,
    icon: Option<String>,
}

impl NotificationItem {
    /// The notification `id` from the app named `app`, saying `summary` and `body`, that arrived
    /// at `time` (seconds since the Unix epoch): of normal urgency, not a toast, with no action
    /// or progress, seen once.
    #[must_use]
    pub fn new(id: u32, (app, summary, body): (String, String, String), time: i64) -> Self {
        Self {
            id,
            app,
            summary,
            body,
            urgency: Urgency::Normal,
            time,
            toast: Toast::Hidden,
            actions: Vec::new(),
            value: None,
            count: 1,
            image: None,
            icon: None,
        }
    }

    /// This entry with the urgency `urgency`.
    #[must_use]
    pub const fn with_urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = urgency;
        self
    }

    /// This entry shown or not as a toast.
    #[must_use]
    pub const fn with_toast(mut self, toast: Toast) -> Self {
        self.toast = toast;
        self
    }

    /// This entry offering `actions`, in the app's order.
    #[must_use]
    pub fn with_actions(mut self, actions: Vec<NotificationAction>) -> Self {
        self.actions = actions;
        self
    }

    /// This entry with a progress of `value`, from 0 to 100.
    #[must_use]
    pub const fn with_value(mut self, value: u8) -> Self {
        self.value = Some(value);
        self
    }

    /// This entry standing for `count` equal notifications.
    #[must_use]
    pub const fn with_count(mut self, count: u32) -> Self {
        self.count = count;
        self
    }

    /// This entry showing the content picture that `ui.image` paints from `image`.
    #[must_use]
    pub fn with_image(mut self, image: String) -> Self {
        self.image = Some(image);
        self
    }

    /// This entry showing the app's icon that `ui.image` paints from `icon`.
    #[must_use]
    pub fn with_icon(mut self, icon: String) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The number the service gave the notification.
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }

    /// The name of the app that sent it.
    #[must_use]
    pub fn app(&self) -> &str {
        &self.app
    }

    /// The title.
    #[must_use]
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// The text under the title.
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// How urgent the app says it is.
    #[must_use]
    pub const fn urgency(&self) -> Urgency {
        self.urgency
    }

    /// When it arrived, or was last replaced or repeated, in seconds since the Unix epoch.
    #[must_use]
    pub const fn time(&self) -> i64 {
        self.time
    }

    /// Whether it is showing as a toast.
    #[must_use]
    pub const fn toast(&self) -> Toast {
        self.toast
    }

    /// What the app offers to do, in its order.
    #[must_use]
    pub fn actions(&self) -> &[NotificationAction] {
        &self.actions
    }

    /// The progress the app sent, from 0 to 100.
    #[must_use]
    pub const fn value(&self) -> Option<u8> {
        self.value
    }

    /// How many equal notifications this entry stands for.
    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    /// The source of the content picture, for `ui.image`.
    #[must_use]
    pub fn image(&self) -> Option<&str> {
        self.image.as_deref()
    }

    /// The source of the app's icon, for `ui.image`.
    #[must_use]
    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }
}

impl fmt::Debug for NotificationItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NotificationItem")
            .field("id", &self.id)
            .field("urgency", &self.urgency)
            .field("time", &self.time)
            .field("toast", &self.toast)
            .field("value", &self.value)
            .field("count", &self.count)
            .field("image", &self.image.is_some())
            .field("icon", &self.icon.is_some())
            .field("actions", &self.actions.len())
            .field("app_bytes", &self.app.len())
            .field("summary_bytes", &self.summary.len())
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

/// What `signals.notifications` holds; the default is unavailable and empty.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NotificationsState {
    available: Service,
    dnd: DoNotDisturb,
    unread: u32,
    urgent: u32,
    items: Vec<NotificationItem>,
}

impl NotificationsState {
    /// The state of a service that is `available` and lists `items`, newest first, all read, with
    /// do not disturb off.
    #[must_use]
    pub const fn new(available: Service, items: Vec<NotificationItem>) -> Self {
        Self {
            available,
            dnd: DoNotDisturb::Inactive,
            unread: 0,
            urgent: 0,
            items,
        }
    }

    /// This state with do not disturb as `dnd`.
    #[must_use]
    pub const fn with_dnd(mut self, dnd: DoNotDisturb) -> Self {
        self.dnd = dnd;
        self
    }

    /// This state with `unread` entries not seen yet.
    #[must_use]
    pub const fn with_unread(mut self, unread: u32) -> Self {
        self.unread = unread;
        self
    }

    /// This state with `urgent` critical entries among the unread ones.
    #[must_use]
    pub const fn with_urgent(mut self, urgent: u32) -> Self {
        self.urgent = urgent;
        self
    }

    /// Whether notifications are being received.
    #[must_use]
    pub const fn available(&self) -> Service {
        self.available
    }

    /// Whether toasts are held back.
    #[must_use]
    pub const fn dnd(&self) -> DoNotDisturb {
        self.dnd
    }

    /// How many entries were not seen yet.
    #[must_use]
    pub const fn unread(&self) -> u32 {
        self.unread
    }

    /// How many of the unread entries are critical.
    #[must_use]
    pub const fn urgent(&self) -> u32 {
        self.urgent
    }

    /// The entries, newest first.
    #[must_use]
    pub fn items(&self) -> &[NotificationItem] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn item() -> NotificationItem {
        NotificationItem::new(
            7,
            ("mail".into(), "Hi".into(), "There".into()),
            1_795_000_000,
        )
    }

    fn to_json(value: &impl Serialize) -> Value {
        serde_json::to_value(value).unwrap()
    }

    #[test]
    fn test_no_debug_output_prints_notification_text() {
        let text = ("zapp".into(), "zsummary".into(), "zbody".into());
        let action = NotificationAction::new("zkey".into(), "zlabel".into());
        let item = NotificationItem::new(7, text, 0).with_actions(vec![action.clone()]);
        let state = NotificationsState::new(Service::Available, vec![item.clone()]);
        let invoke = NotificationRequest::Invoke(Invocation::new(7, "zkey".into()));
        let printed = format!("{action:?} {item:?} {state:?} {invoke:?}");
        for secret in ["zapp", "zsummary", "zbody", "zkey", "zlabel"] {
            assert!(!printed.contains(secret), "{secret} in {printed}");
        }
        assert!(printed.contains("id: 7"), "{printed}");
    }

    #[test]
    fn test_a_token_is_printed_only_as_present_or_not() {
        let without = Invocation::new(7, "reply".into());
        let with = without
            .clone()
            .with_token(ActivationToken::new("ztoken".into()));
        let printed = format!("{with:?} {:?}", NotificationRequest::Invoke(with.clone()));
        assert!(!printed.contains("ztoken"), "{printed}");
        assert!(printed.contains("token: Some(ActivationToken"), "{printed}");
        assert!(format!("{without:?}").contains("token: None"));
    }

    #[test]
    fn test_the_default_state_is_unavailable_and_empty() {
        assert_eq!(
            to_json(&NotificationsState::default()),
            json!({"available": false, "dnd": false, "unread": 0, "urgent": 0, "items": []})
        );
    }

    #[test]
    fn test_a_state_serialises_what_the_service_set() {
        let state = NotificationsState::new(Service::Available, Vec::new())
            .with_dnd(DoNotDisturb::Active)
            .with_unread(3)
            .with_urgent(1);
        assert_eq!(
            to_json(&state),
            json!({"available": true, "dnd": true, "unread": 3, "urgent": 1, "items": []})
        );
    }

    #[test]
    fn test_an_item_serialises_with_exactly_its_twelve_keys() {
        assert_eq!(
            to_json(&item()),
            json!({
                "id": 7, "app": "mail", "summary": "Hi", "body": "There", "urgency": "normal",
                "time": 1_795_000_000, "toast": false, "actions": [], "value": null, "count": 1,
                "image": null, "icon": null
            })
        );
    }

    #[test]
    fn test_a_full_item_serialises_its_toast_actions_value_and_count() {
        let actions = vec![
            NotificationAction::new("default".into(), "Open".into()),
            NotificationAction::new("reply".into(), "Reply".into()),
        ];
        let full = item()
            .with_toast(Toast::Shown)
            .with_actions(actions)
            .with_value(40)
            .with_count(2)
            .with_image("notification:1".into())
            .with_icon("notification:2".into());
        let value = to_json(&full);
        assert_eq!(value["image"], "notification:1");
        assert_eq!(value["icon"], "notification:2");
        assert_eq!(value["toast"], true);
        assert_eq!(value["value"], 40);
        assert_eq!(value["count"], 2);
        assert_eq!(
            value["actions"],
            json!([{"key": "default", "label": "Open"}, {"key": "reply", "label": "Reply"}])
        );
    }

    #[test]
    fn test_each_urgency_is_its_lower_case_name() {
        for (urgency, name) in [
            (Urgency::Low, "low"),
            (Urgency::Normal, "normal"),
            (Urgency::Critical, "critical"),
        ] {
            assert_eq!(to_json(&item().with_urgency(urgency))["urgency"], name);
        }
    }
}
