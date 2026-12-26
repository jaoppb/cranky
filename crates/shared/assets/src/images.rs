//! Where an `embedded:<name>` image comes from: the config `images/` directory, the `images/` of
//! the assets directory, then the binary. The image store reads the same directories
//! ([`image_dirs`]), so the listing cannot disagree with the bar.

use super::AssetOrigin;
use cranky_embedded::images;
use cranky_env::domain::{AppEnvironment, AssetsDir};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The directories images are looked for in, the user's before the assets directory's.
#[must_use]
pub fn image_dirs(env: &AppEnvironment) -> Vec<PathBuf> {
    let user = env.config_dir().images_dir();
    let assets = env.assets_dir().map(AssetsDir::images_dir);
    std::iter::once(user).chain(assets).collect()
}

/// Where the image `name` would be read from, if any place has it.
#[must_use]
pub fn image_origin(env: &AppEnvironment, name: &str) -> Option<AssetOrigin> {
    let user = env.config_dir().images_dir().join(name);
    if user.exists() {
        return Some(AssetOrigin::User(user));
    }
    builtin_origin(env, name)
}

fn builtin_origin(env: &AppEnvironment, name: &str) -> Option<AssetOrigin> {
    let assets = env.assets_dir().map(|dir| dir.images_dir().join(name));
    assets
        .filter(|path| path.exists())
        .map(AssetOrigin::AssetsDir)
        .or_else(|| images::source(name).map(|_| AssetOrigin::Embedded))
}

/// The bytes of the builtin image `name`: the copy the bar shows when the user has none of that
/// name, from the assets directory or else the binary.
#[must_use]
pub fn builtin_image(env: &AppEnvironment, name: &str) -> Option<Vec<u8>> {
    match builtin_origin(env, name)? {
        AssetOrigin::AssetsDir(path) | AssetOrigin::User(path) => std::fs::read(path).ok(),
        AssetOrigin::Embedded => images::source(name).map(<[u8]>::to_vec),
    }
}

/// The name of every image any of the three places holds, sorted.
#[must_use]
pub fn image_names(env: &AppEnvironment) -> BTreeSet<String> {
    let mut names = builtin_image_names(env);
    names.extend(files_in(&env.config_dir().images_dir()));
    names
}

/// The name of every image the binary or the assets directory holds, sorted: the images that
/// can be ejected.
#[must_use]
pub fn builtin_image_names(env: &AppEnvironment) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = images::file_names().map(str::to_owned).collect();
    if let Some(dir) = env.assets_dir() {
        names.extend(files_in(&dir.images_dir()));
    }
    names
}

/// The names of the files of `dir`; none when it cannot be read.
fn files_in(dir: &Path) -> impl Iterator<Item = String> + use<> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::TestHome;

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn test_the_users_image_wins_and_only_builtins_can_be_copied() {
        let home = TestHome::new("assets-images");
        let env = home.assets_env();
        let user = env.config_dir().images_dir();
        let assets = home.assets_path().join("images");
        write(&user, "mine.svg", "user");
        write(&user, "cog.svg", "user");
        write(&assets, "cog.svg", "assets");
        std::fs::create_dir_all(assets.join("folder")).unwrap();

        assert_eq!(
            image_names(&env).into_iter().collect::<Vec<_>>(),
            ["cog-pressed.svg", "cog.svg", "mine.svg"]
        );
        assert_eq!(
            builtin_image_names(&env).into_iter().collect::<Vec<_>>(),
            ["cog-pressed.svg", "cog.svg"]
        );
        assert_eq!(
            image_origin(&env, "cog.svg"),
            Some(AssetOrigin::User(user.join("cog.svg")))
        );
        assert_eq!(builtin_image(&env, "cog.svg").unwrap(), b"assets");
        assert_eq!(builtin_image(&env, "mine.svg"), None);
        assert_eq!(image_origin(&env, "nope.svg"), None);
    }
}
