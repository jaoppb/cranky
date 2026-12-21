//! The stats reply, kept under the line limit a client reads.
use super::StatsAnswer;
use crate::domain::{ErrorCode, ErrorReply, MAX_LINE_BYTES, Reply, encode_reply};
use crate::instances::Answer;

/// The reply that carries `answer`, or the `reply_too_large` error when its line, newline
/// included, would be longer than a client reads. `name` is the module the request asked for, if
/// it named one.
///
/// # Errors
///
/// Returns [`ErrorCode::ReplyTooLarge`] when the answer does not fit.
pub fn stats_reply(answer: StatsAnswer, name: Option<&str>) -> Reply {
    let reply: Reply = Ok(Answer::Stats(answer));
    if encode_reply(&reply).len() <= MAX_LINE_BYTES {
        return reply;
    }
    let message = name.map_or_else(
        || "the stats of every module do not fit in one reply; pass a module name".to_owned(),
        |name| format!("the stats of {name:?} do not fit in one reply"),
    );
    Err(ErrorReply::new(ErrorCode::ReplyTooLarge, message))
}
