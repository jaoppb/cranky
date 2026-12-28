use crate::domain::cache::MAX_SOURCE_BYTES;
use crate::domain::errors::ImageError;
use rustix::fs::{Mode, OFlags};
use std::fs::File;
use std::io::{Error, Read};
use std::path::Path;

/// The bytes of the regular file at `path`, or of the one a link there leads to, refusing one
/// over [`MAX_SOURCE_BYTES`]. A device or a FIFO is refused, and never waited on.
pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, ImageError> {
    // Looked at first so that a device is not even opened; the opened file is checked again.
    let found = std::fs::metadata(path).map_err(|source| read_error(path, source))?;
    if !found.is_file() {
        return Err(not_regular(path));
    }
    read_opened(path)
}

/// Opens `path` without blocking and reads it only if what was opened is a regular file, so
/// nothing swapped in after a first look is read.
fn read_opened(path: &Path) -> Result<Vec<u8>, ImageError> {
    let file = open(path).map_err(|source| read_error(path, source))?;
    let opened = file.metadata().map_err(|source| read_error(path, source))?;
    if !opened.is_file() {
        return Err(not_regular(path));
    }
    if opened.len() > MAX_SOURCE_BYTES {
        return Err(too_large());
    }
    read_bounded(file).map_err(|source| read_error(path, source))?
}

/// Opens `path` for reading; a FIFO with no writer opens at once instead of waiting for one.
fn open(path: &Path) -> std::io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    Ok(rustix::fs::open(path, flags, Mode::empty())?.into())
}

/// What `file` holds, reading one byte past the limit at most: it may have grown since its size
/// was read.
fn read_bounded(file: File) -> std::io::Result<Result<Vec<u8>, ImageError>> {
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)?;
    let fits = u64::try_from(bytes.len()).is_ok_and(|length| length <= MAX_SOURCE_BYTES);
    Ok(if fits { Ok(bytes) } else { Err(too_large()) })
}

fn read_error(path: &Path, source: Error) -> ImageError {
    ImageError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn not_regular(path: &Path) -> ImageError {
    read_error(path, Error::other("not a regular file"))
}

const fn too_large() -> ImageError {
    ImageError::TooLarge {
        limit: MAX_SOURCE_BYTES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::fs::{CWD, FileType, mknodat};
    use std::os::unix::fs::symlink;

    fn fifo(name: &str) -> std::path::PathBuf {
        let path = directory(name).join("pipe");
        let _ = std::fs::remove_file(&path);
        mknodat(CWD, &path, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
        path
    }

    /// The open itself must not wait for a writer: it is what runs when a FIFO is swapped in
    /// after the first look.
    #[test]
    fn a_fifo_with_no_writer_is_refused_without_waiting() {
        let path = fifo("fifo");
        let (done, waited) = std::sync::mpsc::channel();
        let opened = path.clone();
        std::thread::spawn(move || done.send(read_opened(&opened).is_err()));
        let refused = waited.recv_timeout(std::time::Duration::from_secs(5));
        assert_eq!(refused, Ok(true));
        assert!(matches!(read_file(&path), Err(ImageError::Read { .. })));
    }

    #[test]
    fn a_link_leads_to_a_regular_file_or_is_refused() {
        let home = directory("links");
        let file = home.join("real.bin");
        std::fs::write(&file, [7]).unwrap();
        let link = |name: &str, target: &Path| {
            let path = home.join(name);
            let _ = std::fs::remove_file(&path);
            symlink(target, &path).unwrap();
            path
        };
        assert_eq!(read_file(&link("to-file", &file)).unwrap(), vec![7]);
        for target in [fifo("linked"), "/dev/zero".into(), home.clone()] {
            let path = link("to-other", &target);
            assert!(read_file(&path).is_err(), "{target:?}");
            assert!(read_opened(&path).is_err(), "{target:?}");
        }
        assert!(read_file(Path::new("/dev/null")).is_err());
    }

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
