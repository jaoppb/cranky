use super::error::EndpointError;
use std::fs::{self, DirBuilder, Permissions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::Path;

/// The mode of the socket directory: only the user can list it or connect to what is in it.
const PRIVATE_MODE: u32 = 0o700;

/// Makes sure `directory` exists, is a directory of the user's and can only be entered by them.
///
/// The user's own runtime directory sets who "the user" is: a directory under it owned by
/// anyone else is refused, and a directory that is not a plain directory (a symlink, say) is
/// refused rather than followed.
///
/// # Errors
///
/// Returns an [`EndpointError`] when the directory cannot be created or inspected, or is not the
/// user's.
pub(super) fn ensure_private(directory: &Path) -> Result<(), EndpointError> {
    let unreadable = |source| EndpointError::Directory {
        path: directory.to_path_buf(),
        source,
    };
    DirBuilder::new()
        .recursive(true)
        .mode(PRIVATE_MODE)
        .create(directory)
        .map_err(unreadable)?;
    let metadata = fs::symlink_metadata(directory).map_err(unreadable)?;
    if !metadata.is_dir() || metadata.uid() != owner_of_parent(directory)? {
        return Err(EndpointError::UnsafeDirectory {
            path: directory.to_path_buf(),
        });
    }
    if metadata.mode() & 0o777 != PRIVATE_MODE {
        fs::set_permissions(directory, Permissions::from_mode(PRIVATE_MODE)).map_err(unreadable)?;
    }
    Ok(())
}

/// The owner of the directory that holds `directory`, which is the user's runtime directory.
fn owner_of_parent(directory: &Path) -> Result<u32, EndpointError> {
    let parent = directory.parent().unwrap_or(directory);
    fs::metadata(parent)
        .map(|metadata| metadata.uid())
        .map_err(|source| EndpointError::Directory {
            path: parent.to_path_buf(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().mode() & 0o777
    }

    #[test]
    fn test_a_new_directory_is_private() {
        let home = crate::test_utils::TestHome::new("socket-dir");
        let directory = home.path().join("runtime").join("cranky");

        ensure_private(&directory).unwrap();

        assert_eq!(mode_of(&directory), 0o700);
    }

    #[test]
    fn test_an_open_directory_is_tightened() {
        let home = crate::test_utils::TestHome::new("socket-dir");
        let directory = home.path().join("cranky");
        fs::create_dir(&directory).unwrap();
        fs::set_permissions(&directory, Permissions::from_mode(0o755)).unwrap();

        ensure_private(&directory).unwrap();

        assert_eq!(mode_of(&directory), 0o700);
    }

    #[test]
    fn test_a_symlink_is_not_followed() {
        let home = crate::test_utils::TestHome::new("socket-dir");
        let target = home.path().join("elsewhere");
        fs::create_dir(&target).unwrap();
        let link = home.path().join("cranky");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let error = ensure_private(&link).unwrap_err();

        assert!(
            matches!(error, EndpointError::UnsafeDirectory { .. }),
            "{error:?}"
        );
    }

    #[test]
    fn test_a_file_in_the_way_is_refused() {
        let home = crate::test_utils::TestHome::new("socket-dir");
        let file = home.path().join("cranky");
        fs::write(&file, "").unwrap();

        assert!(ensure_private(&file).is_err());
    }
}
