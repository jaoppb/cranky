//! The folder of saved data, listed without reading any of its files.
use super::FOLDER;
use super::disk::is_missing;
use crate::domain::{FileState, ListError, OwnerName, SavedFile};
use std::fs::{self, DirEntry};
use std::io;
use std::path::Path;

/// The endings of the names of the files listed, with what each says of the file.
const ENDINGS: [(&str, FileState); 2] =
    [(".json", FileState::Saved), (".json.bad", FileState::Bad)];

/// The files of saved data under `state_dir`, by owner with the saved file first. Only regular
/// files named after an owner count; no folder is no files.
///
/// # Errors
///
/// Returns a [`ListError`] when the folder is there but cannot be read.
pub fn saved_files(state_dir: &Path) -> Result<Vec<SavedFile>, ListError> {
    list(&state_dir.join(FOLDER))
}

pub(super) fn list(folder: &Path) -> Result<Vec<SavedFile>, ListError> {
    let failed = |source| ListError::new(folder.to_path_buf(), source);
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if is_missing(&error) => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut files = entries
        .filter_map(|entry| entry.and_then(|entry| saved_file(&entry)).transpose())
        .collect::<io::Result<Vec<_>>>()
        .map_err(failed)?;
    files.sort();
    Ok(files)
}

/// The file `entry` is, `None` when it is not one of saved data.
fn saved_file(entry: &DirEntry) -> io::Result<Option<SavedFile>> {
    let Some((owner, state)) = entry.file_name().to_str().and_then(owner_of) else {
        return Ok(None);
    };
    // The metadata of the entry itself: a link is not a regular file.
    let metadata = match entry.metadata() {
        Ok(metadata) => metadata,
        Err(error) if is_missing(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let file = SavedFile::new(owner, state, metadata.len());
    Ok(metadata.is_file().then_some(file))
}

/// The owner a file name belongs to.
fn owner_of(name: &str) -> Option<(OwnerName, FileState)> {
    let named = |(ending, state): &(&str, FileState)| Some((name.strip_suffix(ending)?, *state));
    let (owner, state) = ENDINGS.iter().find_map(named)?;
    Some((OwnerName::parse(owner).ok()?, state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::TestHome;

    #[test]
    fn only_the_regular_files_of_owners_are_listed_in_order() {
        let home = TestHome::new("saved-files");
        let data = home.path().join("data");
        std::fs::create_dir_all(data.join("folder.json")).unwrap();
        for name in ["b.json", "a.json.bad", "a.json", "c.json.tmp", "notes.txt"] {
            std::fs::write(data.join(name), "{}").unwrap();
        }
        std::os::unix::fs::symlink(data.join("b.json"), data.join("link.json")).unwrap();

        let files = saved_files(home.path()).unwrap();

        let listed: Vec<_> = files
            .iter()
            .map(|file| (file.owner().as_str(), file.state(), file.bytes()))
            .collect();
        assert_eq!(
            listed,
            [
                ("a", FileState::Saved, 2),
                ("a", FileState::Bad, 2),
                ("b", FileState::Saved, 2),
            ]
        );
    }

    #[test]
    fn a_state_directory_with_no_data_folder_lists_nothing() {
        let home = TestHome::new("no-saved-files");

        assert_eq!(saved_files(home.path()).unwrap().len(), 0);
    }
}
