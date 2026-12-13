//! What the `sys` table does the same in both engines: the host name, the environment and the
//! shell commands.

/// The machine's name: `$HOSTNAME`, else `$HOST`, else `/etc/hostname` trimmed, else
/// `"localhost"`.
pub(in crate::adapters) fn hostname() -> String {
    hostname_from(
        |name| std::env::var(name).ok(),
        std::fs::read_to_string("/etc/hostname").ok(),
    )
}

/// The host name given the environment `var` reads and the contents of `/etc/hostname`, if any.
fn hostname_from(var: impl Fn(&str) -> Option<String>, file: Option<String>) -> String {
    var("HOSTNAME")
        .or_else(|| var("HOST"))
        .or_else(|| file.map(|contents| contents.trim().to_string()))
        .unwrap_or_else(|| "localhost".to_string())
}

/// The environment variable `name`, if it is set to valid text.
pub(in crate::adapters) fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Starts `cmd` with `sh -c` without waiting for it; a failed start is ignored.
pub(in crate::adapters) fn run_shell_command(cmd: &str) {
    let _ = std::process::Command::new("sh").arg("-c").arg(cmd).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hostname_prefers_hostname_then_host_then_the_file_then_localhost() {
        let both = |name: &str| Some(format!("{name}-env"));
        assert_eq!(hostname_from(both, Some("file\n".into())), "HOSTNAME-env");
        let host_only = |name: &str| (name == "HOST").then(|| "host-env".to_string());
        assert_eq!(hostname_from(host_only, Some("file".into())), "host-env");
        assert_eq!(hostname_from(|_| None, Some(" file \n".into())), "file");
        assert_eq!(hostname_from(|_| None, None), "localhost");
    }

    #[test]
    fn test_env_var_is_none_when_unset() {
        assert_eq!(env_var("CRANKY_SURELY_UNSET_VARIABLE_204"), None);
        assert!(env_var("PATH").is_some());
    }
}
