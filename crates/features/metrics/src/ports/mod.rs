//! What the disk readings need from the machine: the mounts it has and the space of each one.
use cranky_events::state::metrics::DiskSpace;
use thiserror::Error;

/// One mounted filesystem, as the mount table describes it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Mount {
    device: String,
    path: String,
    file_system: String,
}

impl Mount {
    /// The mount of `file_system` from `device` at `mount_point`.
    #[must_use]
    pub fn new(
        device: impl Into<String>,
        mount_point: impl Into<String>,
        file_system: impl Into<String>,
    ) -> Self {
        Self {
            device: device.into(),
            path: mount_point.into(),
            file_system: file_system.into(),
        }
    }

    /// The mounted device, which is the name the disk is reported under.
    #[must_use]
    pub fn device(&self) -> &str {
        &self.device
    }

    /// The directory the filesystem is mounted at.
    #[must_use]
    pub fn mount_point(&self) -> &str {
        &self.path
    }
}

/// Why the mounts of the machine could not be listed.
#[derive(Debug, Error)]
#[error("cannot read the mount table: {0}")]
pub struct MountListError(#[from] std::io::Error);

/// Where the mounts and their space are read from.
pub trait DiskSource: Send + Sync {
    /// Every mount to report, in the order to report them, without touching any mount point.
    ///
    /// # Errors
    ///
    /// Returns [`MountListError`] when the mount table cannot be read.
    fn mounts(&self) -> Result<Vec<Mount>, MountListError>;

    /// The space of `mount`, or `None` when the query fails or the filesystem has no blocks.
    /// It blocks for as long as the filesystem takes to answer, which may be forever, so it is
    /// called off the async runtime.
    fn space(&self, mount: &Mount) -> Option<DiskSpace>;
}
