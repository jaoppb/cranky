//! `module list`, `style list`, `lib list` and `image list`.

use super::Format;
use crate::app::builtins::{BuiltinModules, script_order};
use cranky_assets as assets;
use cranky_assets::AssetOrigin;
use cranky_canvas::adapters::font::CosmicFontValidatorAdapter;
use cranky_config::adapters::ConfigAdapter;
use cranky_config::domain::{Config, EngineSelection, ResolutionConfig};
use cranky_env::domain::AppEnvironment;
use cranky_primitives::ModuleName;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// One module, library, style sheet or image and the copy that wins.
struct Entry {
    name: String,
    engine: Option<String>,
    origin: &'static str,
    path: Option<PathBuf>,
}

impl Entry {
    fn new(name: String, engine: Option<&str>, place: &AssetOrigin) -> Self {
        let origin = match place {
            AssetOrigin::User(_) => "user",
            AssetOrigin::AssetsDir(_) => "assets_dir",
            AssetOrigin::Embedded => "embedded",
        };
        Self {
            name,
            engine: engine.map(str::to_owned),
            origin,
            path: place.path().map(Path::to_path_buf),
        }
    }

    fn json(&self) -> Value {
        let mut entry = json!({ "name": self.name, "origin": self.origin, "path": self.path });
        if let (Some(engine), Some(object)) = (&self.engine, entry.as_object_mut()) {
            object.insert("engine".to_owned(), json!(engine));
        }
        entry
    }

    /// The table cells; the engine column exists for modules and libraries only.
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

/// The configuration the bar would run with, or the defaults when the file is missing or does
/// not load: a listing is for looking, so it never fails on the config.
fn configuration(env: &AppEnvironment) -> Config {
    ConfigAdapter::new(CosmicFontValidatorAdapter::new(), env)
        .load_initial()
        .unwrap_or_default()
}

/// Every module and the script the bar loads for it, as `format` says, resolved in the order
/// of the `[resolution]` table and with the engine each `[modules.<name>]` pins.
pub(super) fn modules(env: &AppEnvironment, format: Format) -> String {
    let config = configuration(env);
    let resolution = *config.resolution();
    let all = BuiltinModules::extensions_for(&EngineSelection::Auto, resolution.prefer_engine());
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let entries: Vec<Entry> = assets::module_names(env, &all)
        .into_iter()
        .filter_map(|name| module_entry(env, &config, &name))
        .collect();
    let layout = Layout {
        key: "modules",
        header: &["NAME", "ENGINE", "ORIGIN", "PATH"],
        resolution: Some(resolution),
    };
    render(&entries, &layout, format)
}

/// The entry of module `name`: the script `config`'s resolution and its engine pin pick.
fn module_entry(env: &AppEnvironment, config: &Config, name: &str) -> Option<Entry> {
    let resolution = config.resolution();
    let pin = config
        .modules()
        .get(&ModuleName::new(name))
        .map_or(EngineSelection::Auto, |module| module.engine().clone());
    let extensions = BuiltinModules::extensions_for(&pin, resolution.prefer_engine());
    let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
    let candidates = assets::Candidates::new(&extensions, script_order(resolution.order()));
    let script = assets::module_scripts(env, name, candidates).next()?;
    Some(Entry::new(
        name.to_owned(),
        Some(script.extension()),
        script.asset().origin(),
    ))
}

/// Every library in each engine it exists for, and the copy the bar loads, as `format` says.
pub(super) fn libraries(env: &AppEnvironment, format: Format) -> String {
    const EXTENSIONS: [&str; 2] = ["lua", "rhai"];
    let entries: Vec<Entry> = assets::library_names(env, &EXTENSIONS)
        .into_iter()
        .flat_map(|name| library_entries(env, &name, &EXTENSIONS))
        .collect();
    let layout = Layout {
        key: "libs",
        header: &["NAME", "ENGINE", "ORIGIN", "PATH"],
        resolution: None,
    };
    render(&entries, &layout, format)
}

/// The entries of the library `name`, one for each of `extensions` some place has it for.
fn library_entries(env: &AppEnvironment, name: &str, extensions: &[&str]) -> Vec<Entry> {
    extensions
        .iter()
        .filter_map(|extension| {
            let asset = assets::library(env, name, extension)?;
            Some(Entry::new(name.to_owned(), Some(extension), asset.origin()))
        })
        .collect()
}

/// Every style sheet and the copy the bar loads for it, as `format` says.
pub(super) fn styles(env: &AppEnvironment, format: Format) -> String {
    let entries = assets::style_names(env).into_iter().filter_map(|name| {
        let asset = assets::stylesheet(env, &name)?;
        Some(Entry::new(name, None, asset.origin()))
    });
    let layout = Layout {
        key: "styles",
        header: &["NAME", "ORIGIN", "PATH"],
        resolution: None,
    };
    render(&entries.collect::<Vec<_>>(), &layout, format)
}

/// Every image `embedded:<name>` can name and the copy the bar shows, as `format` says.
pub(super) fn images(env: &AppEnvironment, format: Format) -> String {
    let entries = assets::image_names(env).into_iter().filter_map(|name| {
        let origin = assets::image_origin(env, &name)?;
        Some(Entry::new(name, None, &origin))
    });
    let layout = Layout {
        key: "images",
        header: &["NAME", "ORIGIN", "PATH"],
        resolution: None,
    };
    render(&entries.collect::<Vec<_>>(), &layout, format)
}

/// How a listing is laid out: the JSON key of its entries, its table header and, for modules,
/// the resolution it was made with.
struct Layout<'layout> {
    key: &'layout str,
    header: &'layout [&'layout str],
    resolution: Option<ResolutionConfig>,
}

/// `entries` as the JSON object `{key: [...]}` or as a table under the header, with the
/// resolution the layout carries reported last.
fn render(entries: &[Entry], layout: &Layout<'_>, format: Format) -> String {
    match format {
        Format::Json => json_document(entries, layout),
        Format::Text => text_table(entries, layout),
    }
}

/// The JSON object of `entries`, with the layout's `resolution` object beside them.
fn json_document(entries: &[Entry], layout: &Layout<'_>) -> String {
    let list: Vec<Value> = entries.iter().map(Entry::json).collect();
    let mut document = json!({ layout.key: list });
    if let (Some(resolution), Some(object)) = (layout.resolution, document.as_object_mut()) {
        object.insert("resolution".to_owned(), resolution_json(resolution));
    }
    format!("{document}\n")
}

/// The table of `entries` under the header, then the layout's resolution on a line of its own.
fn text_table(entries: &[Entry], layout: &Layout<'_>) -> String {
    let head = layout
        .header
        .iter()
        .map(|cell| (*cell).to_owned())
        .collect();
    let rows: Vec<Vec<String>> = std::iter::once(head)
        .chain(entries.iter().map(Entry::cells))
        .collect();
    let footer = layout.resolution.map_or_else(String::new, |resolution| {
        format!(
            "\nresolution: {}, prefer {}\n",
            resolution.order().as_str(),
            resolution.prefer_engine().as_str()
        )
    });
    format!("{}{footer}", table(&rows))
}

/// The resolution as the JSON object `module list` reports.
fn resolution_json(resolution: ResolutionConfig) -> Value {
    json!({
        "order": resolution.order().as_str(),
        "prefer_engine": resolution.prefer_engine().as_str(),
    })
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
