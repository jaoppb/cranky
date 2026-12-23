//! The space of one filesystem, asked of the kernel with `statvfs`.
use cranky_events::state::metrics::{DiskSpace, MemoryBytes};
use rustix::fs::{StatVfs, statvfs};
use rustix::io::{Errno, retry_on_intr};

/// The space of the filesystem mounted at `mount_point`, or `None` when the query fails or the
/// filesystem has no blocks. Blocks until the filesystem answers.
pub(super) fn space_at(mount_point: &str) -> Option<DiskSpace> {
    let stat: Result<StatVfs, Errno> = retry_on_intr(|| statvfs(mount_point));
    let stat = stat.ok()?;
    space(stat.f_frsize, stat.f_blocks, stat.f_bavail)
}

/// The space of `blocks` blocks of `block_size` bytes of which `available` are free to use, or
/// `None` when that is no space at all.
fn space(block_size: u64, blocks: u64, available: u64) -> Option<DiskSpace> {
    let total = block_size.saturating_mul(blocks);
    let available = block_size.saturating_mul(available);
    (total > 0).then(|| {
        DiskSpace::new(
            MemoryBytes::new(total),
            MemoryBytes::new(available),
            MemoryBytes::new(total.saturating_sub(available)),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(total: u64, available: u64, used: u64) -> DiskSpace {
        DiskSpace::new(
            MemoryBytes::new(total),
            MemoryBytes::new(available),
            MemoryBytes::new(used),
        )
    }

    #[test]
    fn test_space_counts_blocks_of_the_fragment_size() {
        assert_eq!(space(4, 100, 30), Some(bytes(400, 120, 280)));
    }

    #[test]
    fn test_a_filesystem_with_no_blocks_has_no_reading() {
        assert_eq!(space(4096, 0, 0), None);
    }

    #[test]
    fn test_a_path_that_does_not_exist_has_no_reading() {
        assert_eq!(space_at("/no/such/mount/point"), None);
        assert!(space_at("/").is_some());
    }
}
