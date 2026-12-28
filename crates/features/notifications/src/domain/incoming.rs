//! One notification as an app sent it, cleaned on the way in.
use super::pictures::Pictures;
use super::{actions, text};
use cranky_events::state::notifications::{NotificationAction, NotificationItem, Urgency};
use std::fmt;

/// The longest tag that counts.
const MAX_TAG_BYTES: usize = 256;

/// Whether an entry stays in the list once its time runs out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lifetime {
    /// Only its toast hides.
    #[default]
    Kept,
    /// The app marked it transient: it closes.
    Transient,
}

/// Whether an entry stays once one of its actions ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Residency {
    /// The action closes it.
    #[default]
    Passing,
    /// The app marked it resident: it stays.
    Resident,
}

/// A notification an app sent; its text is cleaned here, so no other text can be stored.
#[derive(Clone)]
pub struct Incoming {
    app: String,
    summary: String,
    body: String,
    replaces_id: u32,
    actions: Vec<NotificationAction>,
    urgency: Urgency,
    expire_timeout: i32,
    lifetime: Lifetime,
    residency: Residency,
    tag: Option<String>,
    value: Option<u8>,
    pictures: Pictures,
}

impl Incoming {
    /// The notification of the app named `app`, saying `summary` and `body`: a new one of normal
    /// urgency, with the default timeout and no action, tag or progress.
    #[must_use]
    pub fn new((app, summary, body): (&str, &str, &str)) -> Self {
        Self {
            app: text::line(app),
            summary: text::line(summary),
            body: text::body(body),
            replaces_id: 0,
            actions: Vec::new(),
            urgency: Urgency::Normal,
            expire_timeout: -1,
            lifetime: Lifetime::Kept,
            residency: Residency::Passing,
            tag: None,
            value: None,
            pictures: Pictures::default(),
        }
    }

    /// This notification replacing the one numbered `replaces_id`, or none when it is 0.
    #[must_use]
    pub const fn with_replaces_id(mut self, replaces_id: u32) -> Self {
        self.replaces_id = replaces_id;
        self
    }

    /// This notification offering the actions of `flat`, which is `key, label, key, label, ...`.
    #[must_use]
    pub fn with_actions(mut self, flat: Vec<String>) -> Self {
        self.actions = actions::paired(flat);
        self
    }

    /// This notification with the urgency `urgency`.
    #[must_use]
    pub const fn with_urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = urgency;
        self
    }

    /// This notification asking to show for `milliseconds`: 0 for until acted on, and any
    /// negative number for the default.
    #[must_use]
    pub const fn with_expire_timeout(mut self, milliseconds: i32) -> Self {
        self.expire_timeout = milliseconds;
        self
    }

    /// This notification kept or not once its time runs out.
    #[must_use]
    pub const fn with_lifetime(mut self, lifetime: Lifetime) -> Self {
        self.lifetime = lifetime;
        self
    }

    /// This notification staying or not once one of its actions ran.
    #[must_use]
    pub const fn with_residency(mut self, residency: Residency) -> Self {
        self.residency = residency;
        self
    }

    /// This notification replacing the one of its app tagged `tag`; an empty tag, or one over
    /// 256 bytes, is no tag.
    #[must_use]
    pub fn with_tag(mut self, tag: String) -> Self {
        self.tag = Some(tag).filter(|tag| !tag.is_empty() && tag.len() <= MAX_TAG_BYTES);
        self
    }

    /// This notification with a progress of `value`, held between 0 and 100.
    #[must_use]
    pub fn with_value(mut self, value: i32) -> Self {
        self.value = u8::try_from(value.clamp(0, 100)).ok();
        self
    }

    /// This notification showing `pictures`.
    #[must_use]
    pub fn with_pictures(mut self, pictures: Pictures) -> Self {
        self.pictures = pictures;
        self
    }

    /// The number of the notification it replaces, or 0.
    pub(super) const fn replaces_id(&self) -> u32 {
        self.replaces_id
    }

    /// The urgency.
    pub(super) const fn urgency(&self) -> Urgency {
        self.urgency
    }

    /// The timeout the app asked for, in milliseconds.
    pub(super) const fn expire_timeout(&self) -> i32 {
        self.expire_timeout
    }

    /// Whether it closes once its time runs out.
    pub(super) const fn lifetime(&self) -> Lifetime {
        self.lifetime
    }

    /// Whether it stays once one of its actions ran.
    pub(super) const fn residency(&self) -> Residency {
        self.residency
    }

    /// Whether it offers an action known as `key`.
    pub(super) fn offers(&self, key: &str) -> bool {
        self.actions.iter().any(|action| action.key() == key)
    }

    /// Whether `other` comes from the same app with the same tag.
    pub(super) fn shares_tag(&self, other: &Self) -> bool {
        self.tag.is_some() && self.tag == other.tag && self.app == other.app
    }

    /// Whether `other` says the same: app, summary, body and urgency.
    pub(super) fn repeats(&self, other: &Self) -> bool {
        self.urgency == other.urgency
            && self.app == other.app
            && self.summary == other.summary
            && self.body == other.body
    }

    /// The published entry `id` that says this, dated `time`.
    pub(super) fn item(&self, id: u32, time: i64) -> NotificationItem {
        let text = (self.app.clone(), self.summary.clone(), self.body.clone());
        let item = NotificationItem::new(id, text, time)
            .with_urgency(self.urgency)
            .with_actions(self.actions.clone());
        let item = self.pictures.named_on(item);
        match self.value {
            Some(value) => item.with_value(value),
            None => item,
        }
    }
}

impl fmt::Debug for Incoming {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Incoming")
            .field("replaces_id", &self.replaces_id)
            .field("urgency", &self.urgency)
            .field("expire_timeout", &self.expire_timeout)
            .field("lifetime", &self.lifetime)
            .field("residency", &self.residency)
            .field("value", &self.value)
            .field("actions", &self.actions.len())
            .field("pictures", &self.pictures)
            .field("app_bytes", &self.app.len())
            .field("summary_bytes", &self.summary.len())
            .field("body_bytes", &self.body.len())
            .field("tag_bytes", &self.tag.as_ref().map(String::len))
            .finish_non_exhaustive()
    }
}
