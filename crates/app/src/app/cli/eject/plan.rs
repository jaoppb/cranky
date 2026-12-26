//! What an eject command would write, worked out before anything is written.

use super::{Eject, EjectError, Engine, Overwrite, Selection, Styles};
use cranky_assets as assets;
use cranky_embedded::config;
use cranky_env::domain::AppEnvironment;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// One file to write.
#[derive(Debug)]
pub(super) struct File {
    path: PathBuf,
    contents: Vec<u8>,
}

impl File {
    /// Writes the file, creating its directory.
    pub(super) fn write(&self) -> Result<(), EjectError> {
        self.write_io().map_err(|source| EjectError::Write {
            path: self.path.clone(),
            source,
        })
    }

    fn write_io(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, &self.contents)
    }

    fn new(path: PathBuf, contents: impl Into<Vec<u8>>) -> Self {
        Self {
            path,
            contents: contents.into(),
        }
    }

    /// The line the command prints once the file is written.
    pub(super) fn line(&self) -> String {
        format!("{}\n", self.path.display())
    }
}

/// The files `eject` writes, checked: every name is a builtin and, unless `--force` was given, no
/// target exists.
pub(super) fn build(env: &AppEnvironment, eject: &Eject) -> Result<Vec<File>, EjectError> {
    let (files, overwrite) = match eject {
        Eject::Module {
            selection,
            engine,
            styles,
            overwrite,
        } => (modules(env, selection, (*engine, *styles))?, *overwrite),
        Eject::Style {
            selection,
            overwrite,
        } => (style_sheets(env, selection)?, *overwrite),
        Eject::Lib {
            selection,
            engine,
            overwrite,
        } => (libraries(env, selection, *engine)?, *overwrite),
        Eject::Image {
            selection,
            overwrite,
        } => (images(env, selection)?, *overwrite),
        Eject::Config { overwrite } => (vec![default_config(env)], *overwrite),
    };
    refuse_existing(files, overwrite)
}

/// The module scripts of `selection` in the `engine` flavour, with their style sheets when
/// `styles` says so.
fn modules(
    env: &AppEnvironment,
    selection: &Selection,
    (engine, styles): (Engine, Styles),
) -> Result<Vec<File>, EjectError> {
    let extension = engine.extension();
    let valid = assets::builtin_module_names(env, &[extension]);
    let mut files = Vec::new();
    for name in names(selection, valid, "module")? {
        let file = format!("{name}.{extension}");
        let script = assets::builtin_script(env, &name, extension)
            .ok_or_else(|| EjectError::Unreadable(file.clone()))?;
        let path = env.config_dir().modules_dir().join(file);
        files.push(File::new(path, script.source()));
        if styles == Styles::Include {
            files.push(style_sheet(env, &name).ok_or(EjectError::NoStyle(name))?);
        }
    }
    Ok(files)
}

/// The libraries of `selection` in the `engine` flavour.
fn libraries(
    env: &AppEnvironment,
    selection: &Selection,
    engine: Engine,
) -> Result<Vec<File>, EjectError> {
    let extension = engine.extension();
    let valid = assets::builtin_library_names(env, &[extension]);
    names(selection, valid, "library")?
        .into_iter()
        .map(|name| library(env, &name, extension))
        .collect()
}

/// The builtin library `name` in the flavour `extension`, as the file it is ejected to.
fn library(env: &AppEnvironment, name: &str, extension: &str) -> Result<File, EjectError> {
    let file = format!("{name}.{extension}");
    let asset = assets::builtin_library(env, name, extension)
        .ok_or_else(|| EjectError::Unreadable(file.clone()))?;
    let path = env.config_dir().lib_dir().join(file);
    Ok(File::new(path, asset.source()))
}

/// The images of `selection`.
fn images(env: &AppEnvironment, selection: &Selection) -> Result<Vec<File>, EjectError> {
    let valid = assets::builtin_image_names(env);
    names(selection, valid, "image")?
        .into_iter()
        .map(|name| {
            let bytes = assets::builtin_image(env, &name)
                .ok_or_else(|| EjectError::Unreadable(name.clone()))?;
            Ok(File::new(env.config_dir().images_dir().join(name), bytes))
        })
        .collect()
}

/// The style sheets of `selection`.
fn style_sheets(env: &AppEnvironment, selection: &Selection) -> Result<Vec<File>, EjectError> {
    let valid = assets::builtin_style_names(env);
    names(selection, valid, "style sheet")?
        .into_iter()
        .map(|name| {
            style_sheet(env, &name).ok_or_else(|| EjectError::Unreadable(format!("{name}.css")))
        })
        .collect()
}

/// The builtin style sheet `name`, as the file it is ejected to.
fn style_sheet(env: &AppEnvironment, name: &str) -> Option<File> {
    let asset = assets::builtin_stylesheet(env, name)?;
    let path = env.config_dir().styles_dir().join(format!("{name}.css"));
    Some(File::new(path, asset.source()))
}

/// The default configuration, as the file the bar reads.
fn default_config(env: &AppEnvironment) -> File {
    File::new(env.config_file().path().to_path_buf(), config::source())
}

/// The names `selection` asks for, once each, when all of them are among `valid`.
fn names(
    selection: &Selection,
    valid: BTreeSet<String>,
    kind: &'static str,
) -> Result<Vec<String>, EjectError> {
    let Selection::Names(asked) = selection else {
        return Ok(valid.into_iter().collect());
    };
    let unknown: Vec<String> = asked
        .iter()
        .filter(|name| !valid.contains(*name))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(EjectError::Unknown {
            kind,
            unknown,
            valid: valid.into_iter().collect(),
        });
    }
    let mut seen = BTreeSet::new();
    Ok(asked
        .iter()
        .filter(|name| seen.insert(*name))
        .cloned()
        .collect())
}

/// `files`, unless one exists and `overwrite` refuses to replace it.
fn refuse_existing(files: Vec<File>, overwrite: Overwrite) -> Result<Vec<File>, EjectError> {
    let existing: Vec<PathBuf> = files
        .iter()
        .filter(|file| file.path.exists())
        .map(|file| file.path.clone())
        .collect();
    if overwrite == Overwrite::Refuse && !existing.is_empty() {
        return Err(EjectError::Exists(existing));
    }
    Ok(files)
}
