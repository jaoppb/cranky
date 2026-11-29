use memmap2::{MmapMut, MmapOptions};
use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::os::fd::OwnedFd;
use std::path::Path;

/// A writable, shared memory mapping of an anonymous file.
#[derive(Debug)]
pub struct SharedMapping {
    mmap: MmapMut,
}

impl SharedMapping {
    /// Creates a file of `len` bytes in `dir`, unlinks it, and maps it.
    ///
    /// Returns the mapping together with the open file, whose descriptor is
    /// what a Wayland buffer pool is created from.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the file cannot be created, sized or mapped.
    pub fn create(len: usize, dir: &Path) -> Result<(Self, File)> {
        let file = create_unlinked_file(len, dir)?;
        // SAFETY: a mapping is undefined behaviour if the file is changed
        // through another mapping or truncated while it is mapped. The file was
        // created and unlinked just above, so no other process can open it by
        // path. Its descriptor leaves this function only through the returned
        // `File`, which Cranky hands to the compositor as a `wl_shm` pool; the
        // compositor reads from the pool and never resizes it.
        let mmap = unsafe { MmapMut::map_mut(&file) }?;
        Ok((Self { mmap }, file))
    }

    /// The mapped bytes.
    #[must_use]
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.mmap
    }
}

/// Copies the first `len` bytes of a `wl_keyboard` keymap file out through a
/// private, read-only mapping, and closes the descriptor.
///
/// Unlike `read`, mapping never moves the descriptor's file offset, which a
/// compositor shares between all its clients (it hands every one the same
/// keymap `memfd`), and it always starts at offset 0. The mapping lives only
/// inside this call, so no reference into it escapes.
///
/// `descriptor` must be the keymap file of a `wl_keyboard.keymap` event: the
/// compositor is trusted not to truncate or write it while this runs.
///
/// # Errors
///
/// Returns an I/O error if the file is shorter than `len`, or cannot be mapped.
pub fn read_keymap_file(descriptor: OwnedFd, len: usize) -> Result<Vec<u8>> {
    let file = File::from(descriptor);
    // Touching a page past the end of the file is a SIGBUS, not an error.
    if usize::try_from(file.metadata()?.len()).is_ok_and(|actual| actual < len) {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "file shorter than mapping",
        ));
    }
    // SAFETY: a mapping is undefined behaviour if the file is truncated while
    // it is mapped, and `MAP_PRIVATE` does not hide a write the file's owner
    // makes through its own descriptor to a page not yet copied. The protocol
    // asks clients to map a keymap `MAP_PRIVATE` (`wl_keyboard` version 7) and
    // the compositor, which already controls all of Cranky's input, is trusted
    // not to truncate or write the file during this call. The length check
    // above only rejects a misreported `size`; it cannot close a later race, so
    // the worst case is a SIGBUS or a garbled keymap, never memory the
    // compositor chooses. The mapping is read here and dropped before return.
    let mmap = unsafe { MmapOptions::new().len(len).map_copy_read_only(&file) }?;
    Ok(mmap.to_vec())
}

fn create_unlinked_file(len: usize, dir: &Path) -> Result<File> {
    let path = dir.join(format!("cranky-shm-{}", uuid::Uuid::new_v4()));

    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)?;

    // Immediately unlink the file so it's only accessible via the FD
    let _ = std::fs::remove_file(&path);
    let len = u64::try_from(len)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    file.set_len(len)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::{SharedMapping, read_keymap_file};
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::fd::OwnedFd;
    use std::path::Path;

    #[test]
    fn the_mapping_is_as_long_as_requested_and_backed_by_the_returned_file() {
        let (mut mapping, mut file) = SharedMapping::create(8, &std::env::temp_dir()).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 8);
        assert_eq!(mapping.bytes_mut().len(), 8);

        mapping
            .bytes_mut()
            .copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);

        let mut read_back = Vec::new();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.read_to_end(&mut read_back).unwrap();
        assert_eq!(read_back, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn a_missing_directory_is_an_error() {
        assert!(SharedMapping::create(64, Path::new("/non_existent_dir_12345")).is_err());
    }

    #[test]
    fn a_length_the_filesystem_cannot_hold_is_an_error() {
        assert!(SharedMapping::create(usize::MAX, &std::env::temp_dir()).is_err());
    }

    /// A file holding `bytes`, with its offset left at the end.
    fn file_with(bytes: &[u8]) -> OwnedFd {
        let (_, mut file) = SharedMapping::create(bytes.len(), &std::env::temp_dir()).unwrap();
        file.write_all(bytes).unwrap();
        OwnedFd::from(file)
    }

    #[test]
    fn a_keymap_file_is_read_from_offset_zero_whatever_the_descriptor_offset() {
        assert_eq!(
            read_keymap_file(file_with(b"keymap"), 6).unwrap(),
            b"keymap"
        );
    }

    #[test]
    fn reading_a_keymap_file_leaves_the_shared_offset_alone() {
        let descriptor = file_with(b"keymap");
        let mut peer = std::fs::File::from(descriptor.try_clone().unwrap());
        peer.seek(SeekFrom::Start(2)).unwrap();
        read_keymap_file(descriptor, 6).unwrap();
        assert_eq!(peer.stream_position().unwrap(), 2);
    }

    #[test]
    fn a_keymap_file_shorter_than_the_length_is_an_error() {
        assert!(read_keymap_file(file_with(b"abc"), 4).is_err());
    }

    #[test]
    fn only_the_requested_prefix_of_a_keymap_file_is_read() {
        assert_eq!(read_keymap_file(file_with(b"abc"), 2).unwrap(), b"ab");
    }

    #[test]
    fn a_zero_length_keymap_file_gives_nothing_or_an_error() {
        assert!(read_keymap_file(file_with(b"abc"), 0).is_ok_and(|bytes| bytes.is_empty()));
    }
}
