//! The mounts of this machine, parsed from `/proc/self/mounts` with sysinfo's rules so the
//! disks reported stay the ones it reports, without touching any mount point.
use super::statvfs::space_at;
use crate::ports::{DiskSource, Mount, MountListError};
use cranky_events::state::metrics::DiskSpace;
use std::collections::HashSet;

/// Where Linux lists the mounts the process sees.
const MOUNT_TABLE: &str = "/proc/self/mounts";

/// Filesystem types that hold no disk, or whose space query may hang.
const IGNORED_FILE_SYSTEMS: [&str; 17] = [
    "rootfs",
    "sysfs",
    "proc",
    "devtmpfs",
    "cgroup",
    "cgroup2",
    "pstore",
    "squashfs",
    "rpc_pipefs",
    "iso9660",
    "devpts",
    "hugetlbfs",
    "mqueue",
    "tmpfs",
    "cifs",
    "nfs",
    "nfs4",
];

/// The mounts of this machine and their space.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SystemDisks;

impl DiskSource for SystemDisks {
    fn mounts(&self) -> Result<Vec<Mount>, MountListError> {
        Ok(parse(&std::fs::read_to_string(MOUNT_TABLE)?))
    }

    fn space(&self, mount: &Mount) -> Option<DiskSpace> {
        space_at(mount.mount_point())
    }
}

/// The mounts of the mount table `table` that are reported, in its order, lines repeating one
/// (device, mount point, filesystem type) folded into the first.
fn parse(table: &str) -> Vec<Mount> {
    let mut seen = HashSet::new();
    table
        .lines()
        .filter_map(mount_of)
        .filter(|mount| seen.insert(mount.clone()))
        .collect()
}

/// The mount one line of the table describes, unless it is one that is not reported.
fn mount_of(line: &str) -> Option<Mount> {
    let mut fields = line.split_whitespace();
    let device = fields.next().unwrap_or_default();
    let mount_point = unescape(fields.next().unwrap_or_default());
    let file_system = fields.next().unwrap_or_default();
    let reported = !is_ignored(file_system) && !is_excluded(device, &mount_point);
    reported.then(|| Mount::new(device, mount_point, file_system))
}

/// `field` with the octal escapes the kernel writes for `\`, space, tab and newline undone.
fn unescape(field: &str) -> String {
    field
        .replace("\\134", "\\")
        .replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
}

fn is_ignored(file_system: &str) -> bool {
    file_system == "autofs" || IGNORED_FILE_SYSTEMS.contains(&file_system)
}

/// Whether the mount of `device` at `mount_point` is a kernel or runtime one. The paths are
/// compared as text, as sysinfo does, so `/system` is excluded along with `/sys`.
fn is_excluded(device: &str, mount_point: &str) -> bool {
    let runtime = mount_point.starts_with("/run") && !mount_point.starts_with("/run/media");
    let kernel = mount_point.starts_with("/sys") || mount_point.starts_with("/proc");
    runtime || kernel || device.starts_with("sunrpc")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `(device, mount point)` of each mount `table` reports.
    fn reported(table: &str) -> Vec<(String, String)> {
        parse(table)
            .iter()
            .map(|mount| (mount.device().to_owned(), mount.mount_point().to_owned()))
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|&(device, path)| (device.to_owned(), path.to_owned()))
            .collect()
    }

    #[test]
    fn test_ignored_file_system_types_are_left_out() {
        let ignored = IGNORED_FILE_SYSTEMS.iter().chain(&["autofs"]);
        let table: String = ignored
            .flat_map(|kind| ["dev /mnt/x ", kind, " rw 0 0\n"])
            .collect();

        assert_eq!(table.lines().count(), 18);
        assert_eq!(parse(&table), []);
    }

    #[test]
    fn test_other_types_are_reported_in_table_order() {
        let table = "/dev/sdb1 /mnt/b ext4 rw 0 0\nphone /home/me/phone fuse.phone rw 0 0\n\
                     overlay /var/merged overlay rw 0 0\n";

        let expected = pairs(&[
            ("/dev/sdb1", "/mnt/b"),
            ("phone", "/home/me/phone"),
            ("overlay", "/var/merged"),
        ]);
        assert_eq!(reported(table), expected);
    }

    #[test]
    fn test_kernel_and_runtime_paths_are_left_out_but_removable_media_is_kept() {
        let table = "a /sys/kernel ext4 rw\nb /proc/x ext4 rw\nc /run/user/1 ext4 rw\n\
                     d /run/media/me/usb vfat rw\nsunrpc /var/rpc ext4 rw\n/dev/sda1 / ext4 rw\n";

        let expected = pairs(&[("d", "/run/media/me/usb"), ("/dev/sda1", "/")]);
        assert_eq!(reported(table), expected);
    }

    #[test]
    fn test_mount_points_are_unescaped() {
        let table = r"/dev/sda1 /mnt/a\040b\011c\012d\134e ext4 rw 0 0";

        let expected = pairs(&[("/dev/sda1", "/mnt/a b\tc\nd\\e")]);
        assert_eq!(reported(table), expected);
    }

    #[test]
    fn test_only_lines_repeating_device_path_and_type_are_folded() {
        let table = "/dev/a /mnt ext4 rw\n/dev/b /mnt ext4 rw\n/dev/a /mnt ext4 ro\n\
                     /dev/a /mnt xfs rw\n";

        let mounts = parse(table);

        let expected = [
            Mount::new("/dev/a", "/mnt", "ext4"),
            Mount::new("/dev/b", "/mnt", "ext4"),
            Mount::new("/dev/a", "/mnt", "xfs"),
        ];
        assert_eq!(mounts, expected);
    }

    #[test]
    fn test_the_host_mount_table_lists_the_root() {
        let mounts = SystemDisks.mounts().unwrap();

        assert!(mounts.iter().any(|mount| mount.mount_point() == "/"));
    }
}
