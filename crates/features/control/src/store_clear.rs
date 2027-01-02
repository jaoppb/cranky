//! `cranky store clear` on the wire: whose saved data to clear, and what was cleared.

use crate::domain::{ErrorCode, ErrorReply};
use serde_json::{Value, json};

/// The `scope` argument that asks for every owner.
const EVERY_OWNER: &str = "all";

/// Whose saved data to clear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClearTarget {
    /// Every owner with something saved.
    All,
    /// The owners of these names.
    Named(Vec<String>),
}

impl ClearTarget {
    /// The `args` of the request line.
    pub(crate) fn args(&self) -> Value {
        match self {
            Self::All => json!({ "scope": EVERY_OWNER }),
            Self::Named(names) => json!({ "names": names }),
        }
    }

    /// The target a request asks for. Every owner has to be asked for by name: a request that
    /// names nothing clears nothing.
    pub(crate) fn from_args(names: Vec<String>, scope: Option<&str>) -> Result<Self, ErrorReply> {
        match (scope, names.is_empty()) {
            (Some(EVERY_OWNER), true) => Ok(Self::All),
            (None, false) => Ok(Self::Named(names)),
            _ => Err(ErrorReply::new(
                ErrorCode::BadRequest,
                "store.clear takes either \"names\" or \"scope\": \"all\"",
            )),
        }
    }
}

/// What a clear did: the owners that had something saved and no longer do, and the files that
/// stay.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClearReport {
    cleared: Vec<String>,
    failures: Vec<String>,
}

impl ClearReport {
    /// A report of `cleared` owners and of `failures`, one line for each owner that keeps a file.
    #[must_use]
    pub const fn new(cleared: Vec<String>, failures: Vec<String>) -> Self {
        Self { cleared, failures }
    }

    /// The owners that were cleared.
    #[must_use]
    pub fn cleared(&self) -> &[String] {
        &self.cleared
    }

    /// Why owners keep a file.
    #[must_use]
    pub fn failures(&self) -> &[String] {
        &self.failures
    }

    /// The `data` of the reply line.
    pub(crate) fn data(&self) -> Value {
        json!({ "cleared": self.cleared, "failed": self.failures })
    }

    /// The report a reply's `data` describes; `None` when it is not one.
    pub(crate) fn from_data(data: &Value) -> Option<Self> {
        let list = |key: &str| {
            let items = data.get(key)?.as_array()?.iter();
            items
                .map(|item| item.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        };
        Some(Self::new(list("cleared")?, list("failed")?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        ControlCommand, decode_reply, decode_request, encode_reply, encode_request,
    };
    use crate::instances::Answer;

    #[test]
    fn test_a_clear_request_round_trips() {
        let named = ClearTarget::Named(vec!["clock".to_owned()]);
        for target in [ClearTarget::All, named] {
            let command = ControlCommand::StoreClear(target);
            let line = encode_request(&command);
            assert!(line.contains("\"cmd\":\"store.clear\""), "{line}");
            assert_eq!(decode_request(line.as_bytes()), Ok(command));
        }
    }

    #[test]
    fn test_a_request_that_names_nothing_or_both_is_refused() {
        for args in ["{}", r#"{"names":[]}"#, r#"{"scope":"all","names":["a"]}"#] {
            let line = format!(r#"{{"v":1,"cmd":"store.clear","args":{args}}}"#);
            let refused = decode_request(line.as_bytes()).unwrap_err();
            assert_eq!(refused.code(), "bad_request", "{args}");
        }
    }

    #[test]
    fn test_a_clear_report_round_trips() {
        let report = ClearReport::new(vec!["clock".to_owned()], vec!["cpu: kept".to_owned()]);
        let reply = Ok(Answer::Cleared(report));
        assert_eq!(decode_reply(encode_reply(&reply).as_bytes()), Some(reply));
    }
}
