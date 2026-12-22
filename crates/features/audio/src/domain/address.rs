//! Which socket a Pulse client connects to. Only a local Unix socket is ever used, so the
//! authentication cookie never leaves the machine.
use std::path::{Path, PathBuf};

/// `PULSE_SERVER` names something other than one local Unix socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

/// The socket to connect to, from the value of `PULSE_SERVER` and the runtime directory: the
/// default socket when the variable is unset or empty, else `unix:<path>` or a bare path, both
/// absolute.
///
/// # Errors
///
/// [`Refused`] for any other value, such as a `tcp:` host, a list or a `{machine-id}` prefix.
pub fn socket(server: Option<&str>, runtime: &Path) -> Result<PathBuf, Refused> {
    let Some(server) = server.filter(|server| !server.is_empty()) else {
        return Ok(runtime.join("pulse/native"));
    };
    let path = server.strip_prefix("unix:").unwrap_or(server);
    if !path.starts_with('/') || server.contains(char::is_whitespace) {
        return Err(Refused);
    }
    Ok(PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(server: Option<&str>) -> Result<PathBuf, Refused> {
        socket(server, Path::new("/run/user/1"))
    }

    #[test]
    fn test_an_unset_or_empty_variable_is_the_runtime_socket() {
        for server in [None, Some("")] {
            assert_eq!(resolved(server), Ok("/run/user/1/pulse/native".into()));
        }
    }

    #[test]
    fn test_a_unix_path_with_or_without_the_prefix_is_used() {
        for server in ["unix:/a/b", "/a/b"] {
            assert_eq!(resolved(Some(server)), Ok("/a/b".into()), "{server}");
        }
    }

    #[test]
    fn test_everything_else_is_refused() {
        for server in [
            "tcp:host",
            "tcp4:host:4713",
            "host",
            "unix:relative",
            "{machine-id}unix:/a/b",
            "/a/b tcp:host",
        ] {
            assert_eq!(resolved(Some(server)), Err(Refused), "{server}");
        }
    }
}
