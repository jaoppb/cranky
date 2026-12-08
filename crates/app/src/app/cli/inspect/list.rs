//! `module list` and `style list`.

use super::Format;
use crate::app::builtins::BuiltinModules;
use cranky_assets as assets;
use cranky_assets::{Asset, AssetOrigin};
use cranky_env::domain::AppEnvironment;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// One module or style sheet and the copy that wins.
struct Entry {
    name: String,
    engine: Option<String>,
    origin: &'static str,
    path: Option<PathBuf>,
}

impl Entry {
    fn new(name: String, engine: Option<&str>, asset: &Asset) -> Self {
        let origin = match asset.origin() {
            AssetOrigin::User(_) => "user",
            AssetOrigin::AssetsDir(_) => "assets_dir",
            AssetOrigin::Embedded => "embedded",
        };
        Self {
            name,
            engine: engine.map(str::to_owned),
            origin,
            path: asset.origin().path().map(Path::to_path_buf),
        }
    }

    fn json(&self) -> Value {
        let mut entry = json!({ "name": self.name, "origin": self.origin, "path": self.path });
        if let (Some(engine), Some(object)) = (&self.engine, entry.as_object_mut()) {
            object.insert("engine".to_owned(), json!(engine));
        }
        entry
    }

    /// The table cells; the engine column exists for modules only.
    fn cells(&self) -> Vec<String> {
        let path = self
            .path
            .as_ref()
            .map_or_else(|| "-".to_owned(), |path| path.display().to_string());
        let engine = self.engine.iter().cloned();
        std::iter::once(self.name.clone())
            .chain(engine)
            .chain([self.origin.to_owned(), path])
            .collect()
    }
}

/// Every module and the script the bar loads for it, as `format` says.
pub(super) fn modules(env: &AppEnvironment, format: Format) -> String {
    let extensions = BuiltinModules::auto_extensions();
    let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
    let entries = assets::module_names(env, &extensions)
        .into_iter()
        .filter_map(|name| {
            let script = assets::module_scripts(env, &name, &extensions).next()?;
            Some(Entry::new(
                name.clone(),
                Some(script.extension()),
                script.asset(),
            ))
        });
    let header = ["NAME", "ENGINE", "ORIGIN", "PATH"];
    render(&entries.collect::<Vec<_>>(), ("modules", &header), format)
}

/// Every style sheet and the copy the bar loads for it, as `format` says.
pub(super) fn styles(env: &AppEnvironment, format: Format) -> String {
    let entries = assets::style_names(env).into_iter().filter_map(|name| {
        let asset = assets::stylesheet(env, &name)?;
        Some(Entry::new(name, None, &asset))
    });
    let header = ["NAME", "ORIGIN", "PATH"];
    render(&entries.collect::<Vec<_>>(), ("styles", &header), format)
}

/// `entries` as the JSON object `{key: [...]}` or as a table under the header, `key` and
/// `header` being the two halves of `layout`.
fn render(entries: &[Entry], layout: (&str, &[&str]), format: Format) -> String {
    let (key, header) = layout;
    match format {
        Format::Json => {
            let list: Vec<Value> = entries.iter().map(Entry::json).collect();
            format!("{}\n", json!({ key: list }))
        }
        Format::Text => {
            let head = header.iter().map(|cell| (*cell).to_owned()).collect();
            let rows: Vec<Vec<String>> = std::iter::once(head)
                .chain(entries.iter().map(Entry::cells))
                .collect();
            table(&rows)
        }
    }
}

/// `rows` with every column but the last padded to its widest cell, one row per line.
pub(in crate::app::cli) fn table(rows: &[Vec<String>]) -> String {
    let columns = rows.first().map_or(0, Vec::len);
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            let cells = rows.iter().filter_map(|row| row.get(column));
            cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
        })
        .collect();
    rows.iter().map(|row| line(row, &widths)).collect()
}

/// One table row: the cells padded to `widths`, joined by two spaces, without trailing blanks.
fn line(row: &[String], widths: &[usize]) -> String {
    let cells: Vec<String> = row
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{cell:<width$}"))
        .collect();
    format!("{}\n", cells.join("  ").trim_end())
}
