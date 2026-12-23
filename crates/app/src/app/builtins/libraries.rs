//! Where the engines read the libraries a script imports: the user's `lib/`, the assets
//! directory's, then the binary.

use cranky_env::domain::AppEnvironment;
use cranky_scripting::ports::LibrarySourcePort;

/// The libraries of an environment; `None`, for a caller that loads no script, has none.
#[derive(Debug, Default)]
pub(super) struct AssetLibraries(Option<AppEnvironment>);

impl AssetLibraries {
    /// The libraries of the environment `env`.
    pub(super) fn from_env(env: &AppEnvironment) -> Self {
        Self(Some(env.clone()))
    }
}

impl LibrarySourcePort for AssetLibraries {
    fn library(&self, name: &str, extension: &str) -> Option<String> {
        let asset = cranky_assets::library(self.0.as_ref()?, name, extension)?;
        Some(asset.source().to_owned())
    }
}
