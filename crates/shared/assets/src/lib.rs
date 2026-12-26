//! Where the builtin module scripts, script libraries and style sheets come from.
//!
//! Each is looked up in three places, the first one that has it winning: the user's own copy in
//! the config directory, then the assets directory (`--assets-dir`), then the copy in the binary
//! ([`cranky_embedded`]). The loaders, and the commands that list or eject assets, all
//! resolve through [`module_scripts`], [`library`] and [`stylesheet`], so they agree on which
//! copy is in use.

mod images;
mod listing;
mod resolve;

pub use images::{builtin_image, builtin_image_names, image_dirs, image_names, image_origin};
pub use listing::{
    builtin_library_names, builtin_module_names, builtin_style_names, library_names, module_names,
    style_names,
};
pub use resolve::{
    Candidates, ModuleScript, ScriptOrder, builtin_library, builtin_script, builtin_stylesheet,
    library, module_scripts, stylesheet,
};

use std::path::{Path, PathBuf};

/// Which of the three places an asset was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetOrigin {
    /// The user's override in the config directory; carries the file.
    User(PathBuf),
    /// The assets directory given with `--assets-dir`; carries the file.
    AssetsDir(PathBuf),
    /// The copy compiled into the binary.
    Embedded,
}

impl AssetOrigin {
    /// The file the asset was read from, none for the copy in the binary.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::User(path) | Self::AssetsDir(path) => Some(path),
            Self::Embedded => None,
        }
    }

    /// A short name for the place, fit for a log field: `user_config`, `assets_dir` or
    /// `embedded_builtin`.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::User(_) => "user_config",
            Self::AssetsDir(_) => "assets_dir",
            Self::Embedded => "embedded_builtin",
        }
    }
}

/// The source of a module script, library or style sheet, and the place it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    origin: AssetOrigin,
    source: String,
}

impl Asset {
    /// Pairs `source` with the `origin` it was read from.
    #[must_use]
    pub const fn new(origin: AssetOrigin, source: String) -> Self {
        Self { origin, source }
    }

    /// The place the asset was read from.
    #[must_use]
    pub const fn origin(&self) -> &AssetOrigin {
        &self.origin
    }

    /// The text of the script or style sheet.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
}

#[cfg(test)]
mod tests;
