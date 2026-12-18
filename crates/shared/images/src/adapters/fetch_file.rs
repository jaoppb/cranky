use crate::domain::cache::MAX_SOURCE_BYTES;
use crate::domain::errors::ImageError;
use std::path::Path;

/// The bytes of the file at `path`, refusing one over [`MAX_SOURCE_BYTES`].
pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, ImageError> {
    let read_error = |source| ImageError::Read {
        path: path.to_path_buf(),
        source,
    };
    let length = std::fs::metadata(path).map_err(read_error)?.len();
    if length > MAX_SOURCE_BYTES {
        return Err(ImageError::TooLarge {
            limit: MAX_SOURCE_BYTES,
        });
    }
    std::fs::read(path).map_err(read_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn directory(name: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("cranky-images-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_file_is_read_back() {
        let path = directory("read").join("a.bin");
        std::fs::write(&path, [1, 2, 3]).unwrap();
        assert_eq!(read_file(&path).unwrap(), vec![1, 2, 3]);
    }

    #[test]
    fn a_missing_file_is_a_read_error() {
        let path = directory("missing").join("nope.png");
        assert!(matches!(read_file(&path), Err(ImageError::Read { .. })));
    }

    #[test]
    fn a_file_over_the_limit_is_too_large() {
        let path = directory("large").join("big.bin");
        File::create(&path)
            .unwrap()
            .set_len(MAX_SOURCE_BYTES + 1)
            .unwrap();
        assert!(matches!(
            read_file(&path),
            Err(ImageError::TooLarge { limit }) if limit == MAX_SOURCE_BYTES
        ));
    }
}
