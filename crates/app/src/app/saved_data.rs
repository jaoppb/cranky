//! Clearing saved data, the same for a running bar and for `cranky store clear` with none.

use cranky_control::domain::{ClearReport, ClearTarget};
use cranky_store::domain::{ListError, OwnerName, OwnerNameError};
use cranky_store::ports::Store;
use std::collections::BTreeSet;
use thiserror::Error;

/// Why nothing was cleared.
#[derive(Debug, Error)]
pub enum ClearError {
    #[error(transparent)]
    Name(#[from] OwnerNameError),
    #[error(transparent)]
    List(#[from] ListError),
}

/// A clear that ran: the owners emptied, and what to answer.
#[derive(Debug)]
pub(super) struct Clearing {
    emptied: BTreeSet<OwnerName>,
    report: ClearReport,
}

impl Clearing {
    /// The owners whose data was dropped: every one named, or every one that had something.
    pub(super) const fn emptied(&self) -> &BTreeSet<OwnerName> {
        &self.emptied
    }

    pub(super) fn into_report(self) -> ClearReport {
        self.report
    }
}

/// Clears `target` from `store`. An owner whose file stays does not stop the others.
///
/// # Errors
///
/// Returns a [`ClearError`], having cleared nothing, for a name that is no owner name or when the
/// saved files cannot be listed.
pub(super) fn clear(store: &dyn Store, target: &ClearTarget) -> Result<Clearing, ClearError> {
    let named = match target {
        ClearTarget::All => None,
        ClearTarget::Named(names) => Some(parse(names)?),
    };
    let saved = store.owners()?;
    let emptied = named.unwrap_or_else(|| saved.clone());
    let report = report_of(store, (&emptied, &saved));
    Ok(Clearing { emptied, report })
}

/// Every name of `names` as an owner name, once each.
fn parse(names: &[String]) -> Result<BTreeSet<OwnerName>, OwnerNameError> {
    names.iter().map(|name| OwnerName::parse(name)).collect()
}

/// Clears the `emptied` owners and says which of the `saved` ones went.
fn report_of(
    store: &dyn Store,
    (emptied, saved): (&BTreeSet<OwnerName>, &BTreeSet<OwnerName>),
) -> ClearReport {
    let mut cleared = Vec::new();
    let mut failures = Vec::new();
    for owner in emptied {
        match store.open(owner).clear() {
            Ok(()) if saved.contains(owner) => cleared.push(owner.as_str().to_owned()),
            Ok(()) => {}
            Err(error) => failures.push(format!("{}: {error}", owner.as_str())),
        }
    }
    ClearReport::new(cleared, failures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_store::adapters::FileStore;
    use cranky_test_utils::TestHome;

    fn named(names: &[&str]) -> ClearTarget {
        ClearTarget::Named(names.iter().map(|name| (*name).to_owned()).collect())
    }

    /// A data folder holding `files`, and the store a command with no bar running uses on it.
    fn home_with(files: &[&str]) -> (TestHome, FileStore) {
        let home = TestHome::new("saved-data");
        let data = home.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        for file in files {
            std::fs::write(data.join(file), "{}").unwrap();
        }
        let store = FileStore::new(home.path());
        (home, store)
    }

    fn present(home: &TestHome, file: &str) -> bool {
        home.path().join("data").join(file).exists()
    }

    #[test]
    fn clearing_a_name_deletes_its_files_and_no_others() {
        let files = ["a.json", "a.json.bad", "a.json.tmp", "b.json"];
        let (home, store) = home_with(&files);

        let report = clear(&store, &named(&["a"])).unwrap().into_report();

        assert_eq!(report.cleared(), ["a"]);
        assert!(files.iter().take(3).all(|file| !present(&home, file)));
        assert!(present(&home, "b.json"));
    }

    #[test]
    fn clearing_all_takes_every_listed_owner_and_leaves_a_lone_temporary_file() {
        let (home, store) = home_with(&["a.json", "b.json.bad", "c.json.tmp"]);

        let report = clear(&store, &ClearTarget::All).unwrap().into_report();

        assert_eq!(report.cleared(), ["a", "b"]);
        assert!(present(&home, "c.json.tmp"));
    }

    #[test]
    fn nothing_saved_is_cleared_without_a_word_and_a_named_temporary_file_goes() {
        let (home, store) = home_with(&["c.json.tmp"]);

        let report = clear(&store, &named(&["c", "d"])).unwrap().into_report();

        assert_eq!(report, ClearReport::default());
        assert!(!present(&home, "c.json.tmp"));
    }

    #[test]
    fn a_bad_name_deletes_nothing() {
        let (home, store) = home_with(&["a.json"]);

        assert!(clear(&store, &named(&["a", ".."])).is_err());

        assert!(present(&home, "a.json"));
    }

    #[test]
    fn a_file_that_stays_is_reported_and_does_not_stop_the_others() {
        let (home, store) = home_with(&["b.json"]);
        std::fs::create_dir_all(home.path().join("data/a.json/held")).unwrap();

        let report = clear(&store, &named(&["a", "b"])).unwrap().into_report();

        assert_eq!(report.cleared(), ["b"]);
        assert_eq!(report.failures().len(), 1);
        assert!(
            report
                .failures()
                .iter()
                .all(|failure| failure.starts_with("a: "))
        );
        assert!(!present(&home, "b.json"));
    }
}
