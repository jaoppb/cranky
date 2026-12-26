//! The `[wording]` table of `config.toml`: whether built-in texts carry their dry remarks, and
//! which of several remarks a place shows.
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher, RandomState};

use serde::Deserialize;

/// Whether a text is followed by its remark.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(from = "bool")]
pub enum Remarks {
    /// The fact, then the remark.
    #[default]
    Shown,
    /// The fact alone.
    Hidden,
}

impl From<bool> for Remarks {
    fn from(remarks: bool) -> Self {
        if remarks { Self::Shown } else { Self::Hidden }
    }
}

/// What picks one remark of a list, rolled once for each load of the configuration so that every
/// module and monitor agrees and no text changes between two renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemarkSeed {
    /// Every list gives its first remark, which keeps tests and golden images the same.
    #[default]
    First,
    /// Each list gives the remark this number picks.
    Rolled(u64),
}

impl RemarkSeed {
    /// A new random seed.
    #[must_use]
    pub fn roll() -> Self {
        Self::Rolled(RandomState::new().hash_one(0_u8))
    }

    fn index<S: AsRef<str>>(self, remarks: &[S]) -> Option<usize> {
        let Self::Rolled(seed) = self else {
            return Some(0);
        };
        let texts: Vec<&str> = remarks.iter().map(AsRef::as_ref).collect();
        let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one((seed, texts));
        let count = u64::try_from(remarks.len()).ok()?;
        usize::try_from(hash.checked_rem(count)?).ok()
    }
}

/// How built-in texts are worded, from the `[wording]` table.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
pub struct Wording {
    #[serde(default)]
    remarks: Remarks,
    #[serde(skip)]
    seed: RemarkSeed,
}

impl Wording {
    /// This wording with `remarks` shown or hidden.
    #[must_use]
    pub const fn with_remarks(mut self, remarks: Remarks) -> Self {
        self.remarks = remarks;
        self
    }

    /// This wording picking remarks with `seed`.
    #[must_use]
    pub const fn with_seed(mut self, seed: RemarkSeed) -> Self {
        self.seed = seed;
        self
    }

    /// Whether remarks are shown.
    #[must_use]
    pub const fn remarks(self) -> Remarks {
        self.remarks
    }

    /// The remark of `remarks` to show; `None` when remarks are hidden or the list is empty.
    #[must_use]
    pub fn remark<S: AsRef<str>>(self, remarks: &[S]) -> Option<&str> {
        if self.remarks == Remarks::Hidden {
            return None;
        }
        remarks.get(self.seed.index(remarks)?).map(AsRef::as_ref)
    }

    /// `fact` followed by a remark of `remarks`, with a full stop between when `fact` closes
    /// with no punctuation; `fact` unchanged when there is no remark to show.
    #[must_use]
    pub fn say<S: AsRef<str>>(self, fact: &str, remarks: &[S]) -> String {
        let Some(remark) = self.remark(remarks) else {
            return fact.to_owned();
        };
        let fact = fact.trim_end();
        let stop = if fact.is_empty() || fact.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        let space = if fact.is_empty() { "" } else { " " };
        format!("{fact}{stop}{space}{remark}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: [&str; 2] = ["one.", "two."];

    #[test]
    fn hidden_remarks_leave_the_fact_as_written() {
        let hidden = Wording::default().with_remarks(Remarks::Hidden);
        assert_eq!(hidden.say("not found ", &LIST), "not found ");
        assert_eq!(hidden.remark(&LIST), None);
    }

    #[test]
    fn the_remark_follows_the_fact_and_a_full_stop_is_added_only_when_missing() {
        let wording = Wording::default();
        assert_eq!(wording.say("not found", &LIST), "not found. one.");
        assert_eq!(wording.say("battery 12%.", &LIST), "battery 12%. one.");
        assert_eq!(wording.say("why?\n", &LIST), "why? one.");
        assert_eq!(wording.say("", &LIST), "one.");
        assert_eq!(wording.say::<&str>("battery", &[]), "battery");
    }

    #[test]
    fn a_rolled_seed_picks_the_same_remark_each_time_and_some_seed_picks_each() {
        let picks: Vec<String> = (0..32)
            .map(|seed| {
                let wording = Wording::default().with_seed(RemarkSeed::Rolled(seed));
                assert_eq!(wording.remark(&LIST), wording.remark(&LIST));
                wording.say("a.", &LIST)
            })
            .collect();
        assert!(picks.contains(&"a. one.".to_owned()));
        assert!(picks.contains(&"a. two.".to_owned()));
        assert_eq!(
            Wording::default()
                .with_seed(RemarkSeed::Rolled(7))
                .remark::<&str>(&[]),
            None
        );
    }
}
