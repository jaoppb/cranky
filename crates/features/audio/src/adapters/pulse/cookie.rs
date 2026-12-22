//! The authentication cookie. It is never logged.
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The length of a cookie.
pub(super) const LENGTH: usize = 256;

/// The first of `candidates` that is a file of 256 bytes, else 256 zero bytes: a server that
/// authenticates by peer credentials accepts those, and one that does not refuses them.
pub(super) fn read(candidates: &[PathBuf]) -> Vec<u8> {
    candidates
        .iter()
        .find_map(|path| read_file(path))
        .unwrap_or_else(|| vec![0; LENGTH])
}

/// The cookie in the file at `path`, when it is a regular file of the right size; no more than a
/// cookie's length is read.
fn read_file(path: &Path) -> Option<Vec<u8>> {
    let length = u64::try_from(LENGTH).ok()?;
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() != length {
        return None;
    }
    let mut cookie = vec![0; LENGTH];
    File::open(path).ok()?.read_exact(&mut cookie).ok()?;
    Some(cookie)
}
