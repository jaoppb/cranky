//! Where an instance keeps its control socket, and the private directory that holds it.
use cranky_env::domain::{InstanceName, XdgRuntimeDir};
use std::path::{Path, PathBuf};

/// Where an instance keeps its control socket and the lock file next to it.
///
/// Both live in `$XDG_RUNTIME_DIR/cranky/`, which only the user can enter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlPaths {
    directory: PathBuf,
    socket: PathBuf,
    lock: PathBuf,
}

impl ControlPaths {
    /// The paths of `instance` under `runtime`.
    #[must_use]
    pub fn new(runtime: &XdgRuntimeDir, instance: &InstanceName) -> Self {
        let directory = runtime.as_path().join("cranky");
        Self {
            socket: directory.join(format!("{instance}.sock")),
            lock: directory.join(format!("{instance}.lock")),
            directory,
        }
    }

    /// The directory that holds the sockets of every instance.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The socket a client connects to and the bar listens on.
    #[must_use]
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The lock file the bar holds while it owns the socket.
    #[must_use]
    pub fn lock(&self) -> &Path {
        &self.lock
    }
}

#[cfg(test)]
mod paths_tests {
    use super::*;

    #[test]
    fn test_paths_sit_under_cranky_in_the_runtime_dir() {
        let runtime = XdgRuntimeDir::new(PathBuf::from("/run/user/1000"));
        let paths = ControlPaths::new(&runtime, &InstanceName::parse("dev").unwrap());

        assert_eq!(paths.directory(), Path::new("/run/user/1000/cranky"));
        assert_eq!(paths.socket(), Path::new("/run/user/1000/cranky/dev.sock"));
        assert_eq!(paths.lock(), Path::new("/run/user/1000/cranky/dev.lock"));
    }

    #[test]
    fn test_instances_get_different_sockets() {
        let runtime = XdgRuntimeDir::new(PathBuf::from("/run/user/1000"));
        let first = ControlPaths::new(&runtime, &InstanceName::parse("wayland-1").unwrap());
        let second = ControlPaths::new(&runtime, &InstanceName::parse("dev").unwrap());

        assert_ne!(first.socket(), second.socket());
        assert_ne!(first.lock(), second.lock());
    }
}
