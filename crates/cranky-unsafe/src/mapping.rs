use memmap2::{Mmap, MmapMut, MmapOptions};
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

/// A read-only, private mapping of the first bytes of a file received from
/// another process.
///
/// Unlike `read`, mapping never moves the descriptor's file offset, which a
/// peer may share with other recipients (a compositor hands every client the
/// same keymap `memfd`), and it always starts at offset 0.
#[derive(Debug)]
pub struct PrivateMapping {
    mmap: Mmap,
}

impl PrivateMapping {
    /// Maps the first `len` bytes of `descriptor` (`MAP_PRIVATE`, read-only) and
    /// closes the descriptor.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the file is shorter than `len`, or cannot be
    /// mapped.
    pub fn new(descriptor: OwnedFd, len: usize) -> Result<Self> {
        let file = File::from(descriptor);
        // Touching a page past the end of the file is a SIGBUS, not an error.
        if usize::try_from(file.metadata()?.len()).is_ok_and(|actual| actual < len) {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "file shorter than mapping",
            ));
        }
        // SAFETY: a mapping is undefined behaviour if the file is truncated while
        // it is mapped. The descriptor comes from the compositor, which for a
        // `wl_keyboard` keymap promises not to change it and expects clients to
        // map it `MAP_PRIVATE` (version 7 of the protocol); the length was
        // checked above.
        let mmap = unsafe { MmapOptions::new().len(len).map_copy_read_only(&file) }?;
        Ok(Self { mmap })
    }

    /// The mapped bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.mmap
    }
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
    use super::{PrivateMapping, SharedMapping};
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
    fn a_private_mapping_reads_from_offset_zero_whatever_the_descriptor_offset() {
        let mapping = PrivateMapping::new(file_with(b"keymap"), 6).unwrap();
        assert_eq!(mapping.bytes(), b"keymap");
    }

    #[test]
    fn a_private_mapping_leaves_the_shared_offset_alone() {
        let descriptor = file_with(b"keymap");
        let mut peer = std::fs::File::from(descriptor.try_clone().unwrap());
        peer.seek(SeekFrom::Start(2)).unwrap();
        PrivateMapping::new(descriptor, 6).unwrap();
        assert_eq!(peer.stream_position().unwrap(), 2);
    }

    #[test]
    fn a_private_mapping_longer_than_the_file_is_an_error() {
        assert!(PrivateMapping::new(file_with(b"abc"), 4).is_err());
    }

    #[test]
    fn a_private_mapping_maps_only_the_requested_prefix() {
        let mapping = PrivateMapping::new(file_with(b"abc"), 2).unwrap();
        assert_eq!(mapping.bytes(), b"ab");
    }
}
