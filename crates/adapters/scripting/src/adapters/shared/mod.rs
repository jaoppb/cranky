//! What both engines share: the rules of the script contract that do not depend on how an engine
//! represents a value.
pub(in crate::adapters) mod audio;
pub(in crate::adapters) mod bar_command;
pub(in crate::adapters) mod bound_value;
pub(in crate::adapters) mod brightness;
pub(in crate::adapters) mod format;
pub(in crate::adapters) mod level;
pub(in crate::adapters) mod library;
pub(in crate::adapters) mod mpris;
pub(in crate::adapters) mod popup;
pub(in crate::adapters) mod process_watch;
pub(in crate::adapters) mod render;
pub(in crate::adapters) mod script_time;
pub(in crate::adapters) mod signals;
pub(in crate::adapters) mod subscriptions;
pub(in crate::adapters) mod sys;
pub(in crate::adapters) mod wording;
