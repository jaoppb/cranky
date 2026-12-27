//! The check that a migration changed nothing: the migrated text is loaded as the bar loads it, and
//! must resolve to the bars and the popup the original described.
//!
//! The loader reads neither `[root]` nor the popup's `embed`, so the original is read here on its
//! own: `[root]` by a small private shape of the keys it had, turned into the `[bar.main]` table
//! they stood for, and every popup `embed` as the `paint` it meant. It is then loaded the same way,
//! without using the rewrite it checks.

use super::compare;
use super::error::MigrateError;
use cranky_config::adapters::dto::ConfigDto;
use cranky_config::domain::{BarsConfig, Config, PopupConfig};
use cranky_config::ports::FontValidatorPort;
use serde::Deserialize;
use toml::{Table, Value};

/// A validator that accepts every font family, since a migration moves keys and never reads one.
struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// The parts of a config file the `[root]` migration depends on.
#[derive(Deserialize)]
struct Legacy {
    root: LegacyRoot,
}

/// The keys `[root]` had: the rest are the options handed to the bar's script.
#[derive(Deserialize)]
struct LegacyRoot {
    #[serde(default = "default_name")]
    name: String,
    #[serde(default = "default_height")]
    height: u32,
    margin: Option<Value>,
    unfocused: Option<LegacyUnfocused>,
    /// Accepted and dropped: nothing ever read it.
    #[serde(rename = "vertical_alignment")]
    _vertical_alignment: Option<Value>,
    #[serde(flatten)]
    options: Table,
}

/// The `[root.unfocused]` keys that became a rule.
#[derive(Deserialize)]
struct LegacyUnfocused {
    height: Option<u32>,
    margin: Option<Value>,
}

fn default_name() -> String {
    "bar".to_owned()
}

const fn default_height() -> u32 {
    30
}

impl Legacy {
    /// The `[bar]` table with the `[bar.main]` that `[root]` stood for.
    fn into_bar(self) -> Value {
        let root = self.root;
        let mut main = Table::new();
        main.insert("module".into(), Value::String(root.name));
        main.insert("size".into(), Value::Integer(i64::from(root.height)));
        main.extend(root.margin.map(|margin| ("margin".to_owned(), margin)));
        if !root.options.is_empty() {
            main.insert("options".into(), Value::Table(root.options));
        }
        if let Some(rule) = root.unfocused.and_then(LegacyUnfocused::into_rule) {
            main.insert("rule".into(), Value::Array(vec![Value::Table(rule)]));
        }
        Value::Table(Table::from_iter([("main".to_owned(), Value::Table(main))]))
    }
}

impl LegacyUnfocused {
    /// The rule for a monitor without focus, or `None` when `[root.unfocused]` sets nothing.
    fn into_rule(self) -> Option<Table> {
        if self.height.is_none() && self.margin.is_none() {
            return None;
        }
        let mut rule = Table::new();
        rule.insert("focused".into(), Value::Boolean(false));
        rule.extend(
            self.height
                .map(|height| ("size".to_owned(), Value::Integer(i64::from(height)))),
        );
        rule.extend(self.margin.map(|margin| ("margin".to_owned(), margin)));
        Some(rule)
    }
}

/// What a migration must not change: the surfaces and the popup a document resolves to.
#[derive(Debug)]
struct Resolved {
    bars: BarsConfig,
    popup: PopupConfig,
}

/// Loads a config document as the bar loads it, and returns what it resolves to.
fn resolved(dto: Result<ConfigDto, String>) -> Result<Resolved, String> {
    let config: Config = dto?.into_domain(&AnyFont).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    Ok(Resolved {
        bars: config.bars().clone(),
        popup: *config.popup(),
    })
}

/// What `original` resolves to, with its `[root]` read as the `[bar.main]` it stood for.
fn resolved_before(original: &str) -> Result<Resolved, String> {
    let mut document: Table = toml::from_str(original).map_err(|error| error.to_string())?;
    if document.remove("root").is_some() {
        let legacy: Legacy = toml::from_str(original).map_err(|error| error.to_string())?;
        document.insert("bar".into(), legacy.into_bar());
    }
    paint_popups(&mut document);
    rename_options(&mut document);
    let dto = Value::Table(document)
        .try_into::<ConfigDto>()
        .map_err(|error| error.to_string());
    resolved(dto)
}

/// Reads the `embed` of every popup table of `document` as its `paint`.
fn paint_popups(document: &mut Table) {
    paint_popup(document.get_mut("popup"));
    let Some(Value::Table(bars)) = document.get_mut("bar") else {
        return;
    };
    for (_, bar) in bars.iter_mut() {
        paint_bar_popups(bar);
    }
}

/// Reads the `embed` of the popup of `bar` and of the popup of each of its rules.
fn paint_bar_popups(bar: &mut Value) {
    paint_popup(bar.get_mut("popup"));
    let Some(Value::Array(rules)) = bar.get_mut("rule") else {
        return;
    };
    for rule in rules {
        paint_popup(rule.get_mut("popup"));
    }
}

/// Moves the `embed` of the popup table `popup` to `paint`, when it sets one.
fn paint_popup(popup: Option<&mut Value>) {
    if let Some(popup) = popup.and_then(Value::as_table_mut) {
        move_embed(popup);
    }
}

/// Moves `embed` of `popup` to `paint`.
fn move_embed(popup: &mut Table) {
    if let Some(paint) = popup.remove("embed") {
        popup.insert("paint".to_owned(), paint);
    }
}

/// Reads the `bar` option of every `drawer_toggle` of a surface or a rule as its `surface`,
/// which wins when both are set.
fn rename_options(document: &mut Table) {
    for table in ["bar", "surface"] {
        let Some(Value::Table(surfaces)) = document.get_mut(table) else {
            continue;
        };
        for (_, surface) in surfaces.iter_mut() {
            rename_surface_options(surface);
        }
    }
}

/// The options of `surface` and of each of its rules.
fn rename_surface_options(surface: &mut Value) {
    rename_drawer_toggle(surface);
    let Some(Value::Array(rules)) = surface.get_mut("rule") else {
        return;
    };
    for rule in rules {
        rename_drawer_toggle(rule);
    }
}

fn rename_drawer_toggle(holder: &mut Value) {
    let options = holder
        .get_mut("modules")
        .and_then(|modules| modules.get_mut("drawer_toggle"))
        .and_then(Value::as_table_mut);
    if let Some(options) = options
        && let Some(bar) = options.remove("bar")
    {
        options.entry("surface").or_insert(bar);
    }
}

/// The surfaces of the config `text`, as the bar loads them.
pub(super) fn bars_of(text: &str) -> Result<BarsConfig, String> {
    resolved_after(text).map(|resolved| resolved.bars)
}

/// What `migrated` resolves to.
fn resolved_after(migrated: &str) -> Result<Resolved, String> {
    resolved(toml::from_str(migrated).map_err(|error| error.to_string()))
}

/// Checks that `migrated` behaves as the surfaces and the popup `original` described, with the
/// `[root]` of `original` read as the bar it stood for.
///
/// # Errors
///
/// Returns [`MigrateError::Invalid`] when `original` does not load, and
/// [`MigrateError::Mismatch`] when `migrated` does not load or behaves otherwise.
pub(super) fn same_config(original: &str, migrated: &str) -> Result<(), MigrateError> {
    let before = resolved_before(original).map_err(MigrateError::Invalid)?;
    let after = resolved_after(migrated).map_err(MigrateError::Mismatch)?;
    if before.popup != after.popup {
        return Err(MigrateError::Mismatch("the popup differs".to_owned()));
    }
    compare::difference(&before.bars, &after.bars)
        .map_or(Ok(()), |found| Err(MigrateError::Mismatch(found)))
}
