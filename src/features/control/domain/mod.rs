//! The commands a client can send, the replies it gets back, and their wire encoding.

mod command;
mod reply;
mod wire;

pub use command::{ControlCommand, ControlRequest};
pub use reply::{ErrorCode, ErrorReply, Reply};
pub use wire::{MAX_LINE_BYTES, decode_reply, decode_request, encode_reply, encode_request};
