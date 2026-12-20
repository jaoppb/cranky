//! `config paths`.

use super::{Format, Origin};
use cranky_env::domain::{AppEnvironment, ConfigDirOrigin};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The rule that picked the config file and the assets directory, which only the command line
/// knows; the config directory carries its own.
#[derive(Debug)]
pub(in crate::app::cli) struct PathOrigins {
    config_file: Origin,
    assets_dir: Option<(PathBuf, Origin)>,
}

impl PathOrigins {
    /// Pairs the origin of the config file with the assets directory as given, absolute and not
    /// checked to exist; none when it was not given.
    pub(in crate::app::cli) const fn new(
        config_file: Origin,
        assets_dir: Option<(PathBuf, Origin)>,
    ) -> Self {
        Self {
            config_file,
            assets_dir,
        }
    }

    /// The rule that picked the config file.
    pub(in crate::app::cli) const fn config_file(&self) -> Origin {
        self.config_file
    }

    /// The assets directory as given and the rule that picked it, none when it was not given.
    pub(in crate::app::cli) const fn assets_dir(&self) -> Option<&(PathBuf, Origin)> {
        self.assets_dir.as_ref()
    }
}

/// One resolved path and the rule that picked it.
struct Line {
    label: &'static str,
    path: Option<PathBuf>,
    origin: &'static str,
    exists: Option<bool>,
}

impl Line {
    fn file(label: &'static str, path: &Path, origin: Origin) -> Self {
        Self {
            label,
            path: Some(path.to_path_buf()),
            origin: origin.word(),
            exists: Some(path.is_file()),
        }
    }

    fn dir(label: &'static str, path: &Path, origin: Origin) -> Self {
        Self {
            label,
            path: Some(path.to_path_buf()),
            origin: origin.word(),
            exists: Some(path.is_dir()),
        }
    }

    const fn assets_unset() -> Self {
        Self {
            label: "assets dir",
            path: None,
            origin: "unset",
            exists: None,
        }
    }

    fn json(&self) -> Value {
        json!({ "path": self.path, "origin": self.origin, "exists": self.exists })
    }

    fn text(&self) -> String {
        let label = self.label;
        let Some(path) = &self.path else {
            return format!("{label:<12} (unset: the builtins come from the binary)\n");
        };
        let missing = if self.exists == Some(true) {
            ""
        } else {
            ", missing"
        };
        format!(
            "{label:<12} {}  ({}{missing})\n",
            path.display(),
            self.origin
        )
    }
}

/// The resolved config file, config directory, assets directory and instance state directory, as `format` says.
pub(super) fn render(env: &AppEnvironment, origins: &PathOrigins, format: Format) -> String {
    let lines = [
        ("config_file", config_file(env, origins)),
        ("config_dir", config_dir(env)),
        ("assets_dir", assets_dir(origins)),
        ("state_dir", state_dir(env)),
    ];
    match format {
        Format::Json => {
            let document: serde_json::Map<String, Value> = lines
                .iter()
                .map(|(key, line)| ((*key).to_owned(), line.json()))
                .collect();
            format!("{}\n", Value::Object(document))
        }
        Format::Text => lines.iter().map(|(_, line)| line.text()).collect(),
    }
}

fn config_file(env: &AppEnvironment, origins: &PathOrigins) -> Line {
    Line::file(
        "config file",
        env.config_file().path(),
        origins.config_file(),
    )
}

fn config_dir(env: &AppEnvironment) -> Line {
    let dir = env.config_dir();
    let origin = match dir.origin() {
        ConfigDirOrigin::Xdg => Origin::Xdg,
        ConfigDirOrigin::Default => Origin::Default,
    };
    Line::dir("config dir", dir.as_path(), origin)
}

fn assets_dir(origins: &PathOrigins) -> Line {
    origins
        .assets_dir()
        .map_or_else(Line::assets_unset, |(path, origin)| {
            Line::dir("assets dir", path, *origin)
        })
}

fn state_dir(env: &AppEnvironment) -> Line {
    Line::dir("state dir", &env.state_dir(), Origin::Instance)
}
