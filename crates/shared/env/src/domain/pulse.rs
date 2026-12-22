//! Where a Pulse server and its authentication cookie are looked for.
use super::HomeDir;
use super::config_dir::config_base;
use std::path::PathBuf;

/// `$PULSE_SERVER`, `$PULSE_COOKIE` and the cookie files a Pulse client reads without them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PulseEnvironment {
    server: Option<String>,
    cookie: Option<PathBuf>,
    cookie_files: Vec<PathBuf>,
}

impl PulseEnvironment {
    /// No server, no cookie and no file to read.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            server: None,
            cookie: None,
            cookie_files: Vec::new(),
        }
    }

    /// The cookie files of this user: `pulse/cookie` under the XDG config base, then
    /// `~/.pulse-cookie`.
    #[must_use]
    pub fn resolve(xdg_config_home: Option<&str>, home: &HomeDir) -> Self {
        let cookie_files = vec![
            config_base(xdg_config_home, home).join("pulse/cookie"),
            home.as_path().join(".pulse-cookie"),
        ];
        Self {
            cookie_files,
            ..Self::empty()
        }
    }

    /// Sets the value of `$PULSE_SERVER`, `None` when unset.
    #[must_use]
    pub fn with_server(mut self, server: Option<String>) -> Self {
        self.server = server;
        self
    }

    /// Sets the value of `$PULSE_COOKIE`, `None` when unset.
    #[must_use]
    pub fn with_cookie(mut self, cookie: Option<PathBuf>) -> Self {
        self.cookie = cookie;
        self
    }

    /// `$PULSE_SERVER` as read.
    #[must_use]
    pub fn server(&self) -> Option<&str> {
        self.server.as_deref()
    }

    /// The cookie files to try, in order: `$PULSE_COOKIE` alone when it is set.
    #[must_use]
    pub fn cookie_candidates(&self) -> &[PathBuf] {
        self.cookie
            .as_ref()
            .map_or(self.cookie_files.as_slice(), std::slice::from_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn home() -> HomeDir {
        HomeDir::new(PathBuf::from("/home/someone"))
    }

    #[test]
    fn test_the_cookie_files_follow_the_xdg_config_base_then_home() {
        let pulse = PulseEnvironment::resolve(Some("/etc/xdg"), &home());
        assert_eq!(
            pulse.cookie_candidates(),
            [
                Path::new("/etc/xdg/pulse/cookie"),
                Path::new("/home/someone/.pulse-cookie")
            ]
        );
        let fallback = PulseEnvironment::resolve(Some("relative"), &home());
        assert_eq!(
            fallback.cookie_candidates().first().map(PathBuf::as_path),
            Some(Path::new("/home/someone/.config/pulse/cookie"))
        );
    }

    #[test]
    fn test_pulse_cookie_is_the_only_candidate_when_set() {
        let pulse = PulseEnvironment::resolve(None, &home()).with_cookie(Some("/c".into()));
        assert_eq!(pulse.cookie_candidates(), [Path::new("/c")]);
    }
}
