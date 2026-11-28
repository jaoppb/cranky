use super::error::EndpointError;
use super::paths::ControlPaths;
use super::socket_dir::ensure_private;
use crate::shared::env::domain::InstanceName;
use std::fs::{self, File, OpenOptions, Permissions, TryLockError};
use std::io::ErrorKind;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener as StdListener, UnixStream};
use tokio::net::UnixListener;

/// The mode of the socket and the lock file: only the user reads or writes them.
const PRIVATE_FILE_MODE: u32 = 0o600;

/// A bar's claim on its instance name: the socket it listens on, and the lock that proves it
/// owns it.
///
/// The claim is released when this is dropped, which also removes the socket. A bar that dies
/// without dropping it leaves the socket behind; the next start finds the file refusing
/// connections and replaces it.
#[derive(Debug)]
pub struct ControlEndpoint {
    pub(super) listener: UnixListener,
    paths: ControlPaths,
    _lock: File,
}

impl ControlEndpoint {
    /// Takes the name `instance` at `paths`, replacing a socket a crashed bar left behind.
    ///
    /// The lock file is held for as long as the endpoint lives, and the check of the old socket
    /// and the bind happen under it, so two bars starting at the same moment cannot both win:
    /// the second finds the lock taken and gives up. Must run inside the Tokio runtime.
    ///
    /// # Errors
    ///
    /// Returns [`EndpointError::AlreadyRunning`] when a bar already owns the name, and another
    /// [`EndpointError`] when the directory, the lock or the socket cannot be set up.
    pub fn bind(paths: &ControlPaths, instance: &InstanceName) -> Result<Self, EndpointError> {
        ensure_private(paths.directory())?;
        let lock = take_lock(paths, instance)?;
        if UnixStream::connect(paths.socket()).is_ok() {
            return Err(already_running(paths, instance));
        }
        remove_stale(paths)?;
        Ok(Self {
            listener: listen(paths)?,
            paths: paths.clone(),
            _lock: lock,
        })
    }

    /// The paths this endpoint listens on.
    #[must_use]
    pub const fn paths(&self) -> &ControlPaths {
        &self.paths
    }
}

impl Drop for ControlEndpoint {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.paths.socket());
    }
}

/// Opens the lock file and locks it, without waiting.
fn take_lock(paths: &ControlPaths, instance: &InstanceName) -> Result<File, EndpointError> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(PRIVATE_FILE_MODE)
        .open(paths.lock())
        .map_err(|source| lock_error(paths, source))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(already_running(paths, instance)),
        Err(TryLockError::Error(source)) => Err(lock_error(paths, source)),
    }
}

/// Removes the socket file a crashed bar left, when there is one.
fn remove_stale(paths: &ControlPaths) -> Result<(), EndpointError> {
    match fs::remove_file(paths.socket()) {
        Err(source) if source.kind() != ErrorKind::NotFound => Err(bind_error(paths, source)),
        _ => Ok(()),
    }
}

/// Binds the socket, readable and writable by the user only.
fn listen(paths: &ControlPaths) -> Result<UnixListener, EndpointError> {
    let bound = StdListener::bind(paths.socket())
        .and_then(|listener| {
            fs::set_permissions(paths.socket(), Permissions::from_mode(PRIVATE_FILE_MODE))?;
            listener.set_nonblocking(true)?;
            UnixListener::from_std(listener)
        })
        .map_err(|source| bind_error(paths, source));
    if bound.is_err() {
        let _ = fs::remove_file(paths.socket());
    }
    bound
}

fn already_running(paths: &ControlPaths, instance: &InstanceName) -> EndpointError {
    EndpointError::AlreadyRunning {
        instance: instance.to_string(),
        path: paths.socket().to_path_buf(),
    }
}

fn lock_error(paths: &ControlPaths, source: std::io::Error) -> EndpointError {
    EndpointError::Lock {
        path: paths.lock().to_path_buf(),
        source,
    }
}

fn bind_error(paths: &ControlPaths, source: std::io::Error) -> EndpointError {
    EndpointError::Bind {
        path: paths.socket().to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::{TestHome, block_on};
    use std::os::unix::fs::MetadataExt;

    fn paths_of(home: &TestHome, name: &str) -> (ControlPaths, InstanceName) {
        let instance = InstanceName::parse(name).unwrap();
        (
            ControlPaths::new(home.xdg_runtime_dir(), &instance),
            instance,
        )
    }

    #[test]
    fn test_binding_creates_a_private_socket_in_a_private_directory() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");

            let endpoint = ControlEndpoint::bind(&paths, &instance).unwrap();

            let directory = fs::metadata(paths.directory()).unwrap();
            assert_eq!(directory.mode() & 0o777, 0o700);
            let socket = fs::metadata(paths.socket()).unwrap();
            assert_eq!(socket.mode() & 0o777, 0o600);
            assert_eq!(endpoint.paths(), &paths);
        });
    }

    #[test]
    fn test_a_second_bar_on_a_taken_name_is_refused_with_the_instance_hint() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            let _first = ControlEndpoint::bind(&paths, &instance).unwrap();

            let error = ControlEndpoint::bind(&paths, &instance).unwrap_err();

            assert!(
                matches!(error, EndpointError::AlreadyRunning { .. }),
                "{error:?}"
            );
            assert!(error.to_string().contains("--instance"), "{error}");
            assert!(paths.socket().exists(), "the running bar keeps its socket");
        });
    }

    #[test]
    fn test_instances_with_different_names_run_side_by_side() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (first_paths, first) = paths_of(&home, "one");
            let (second_paths, second) = paths_of(&home, "two");

            let _one = ControlEndpoint::bind(&first_paths, &first).unwrap();
            let _two = ControlEndpoint::bind(&second_paths, &second).unwrap();

            assert!(first_paths.socket().exists() && second_paths.socket().exists());
        });
    }

    #[test]
    fn test_a_socket_left_by_a_crashed_bar_is_replaced() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            ensure_private(paths.directory()).unwrap();
            // A bound socket whose listener is gone refuses connections, as a crash leaves it.
            drop(StdListener::bind(paths.socket()).unwrap());
            assert!(paths.socket().exists());

            let endpoint = ControlEndpoint::bind(&paths, &instance).unwrap();

            assert!(UnixStream::connect(endpoint.paths().socket()).is_ok());
        });
    }

    #[test]
    fn test_a_live_listener_without_the_lock_still_counts_as_running() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            ensure_private(paths.directory()).unwrap();
            let _foreign = StdListener::bind(paths.socket()).unwrap();

            let error = ControlEndpoint::bind(&paths, &instance).unwrap_err();

            assert!(
                matches!(error, EndpointError::AlreadyRunning { .. }),
                "{error:?}"
            );
            assert!(paths.socket().exists(), "a live socket is never removed");
        });
    }

    #[test]
    fn test_dropping_the_endpoint_frees_the_name() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");

            drop(ControlEndpoint::bind(&paths, &instance).unwrap());

            assert!(!paths.socket().exists());
            assert!(ControlEndpoint::bind(&paths, &instance).is_ok());
        });
    }

    #[test]
    fn test_a_lock_held_by_another_starter_stops_this_one() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            ensure_private(paths.directory()).unwrap();
            let holder = take_lock(&paths, &instance).unwrap();

            let error = ControlEndpoint::bind(&paths, &instance).unwrap_err();

            assert!(
                matches!(error, EndpointError::AlreadyRunning { .. }),
                "{error:?}"
            );
            drop(holder);
            assert!(ControlEndpoint::bind(&paths, &instance).is_ok());
        });
    }
}
