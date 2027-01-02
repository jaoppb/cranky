//! The style resolver of a running module, which follows the sheets its libraries declare.
use super::fonts::FontWarnings;
use crate::app::builtins;
use cranky_env::domain::AppEnvironment;
use cranky_module_runtime::ports::LibraryRecord;
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::styling::domain::{ComputedStyle, ElementQuery, InheritedStyle, StyleSheetName};
use cranky_render::styling::ports::StyleResolverPort;
use std::sync::{Arc, Mutex};

/// Where the sheets of one module are read from and who hears of their fonts.
pub(super) struct SheetLoading {
    app_env: Arc<AppEnvironment>,
    fonts: Option<Arc<FontWarnings>>,
}

impl SheetLoading {
    pub(super) const fn new(
        app_env: Arc<AppEnvironment>,
        fonts: Option<Arc<FontWarnings>>,
    ) -> Self {
        Self { app_env, fonts }
    }
}

/// The resolver built for the declarations there were at the time.
struct Composed {
    declared: usize,
    resolver: Arc<CompositeStyleResolver>,
}

/// Resolves with a module's own sheets and those of its libraries, rebuilt when a library loaded
/// late declares another.
pub(super) struct LiveStyles {
    own: Vec<StyleSheetName>,
    record: LibraryRecord,
    loading: SheetLoading,
    composed: Mutex<Composed>,
}

impl LiveStyles {
    /// The resolver of the module whose own list is `own` and whose libraries fill `record`.
    pub(super) fn new(
        (own, record): (&[StyleSheetName], LibraryRecord),
        loading: SheetLoading,
    ) -> Self {
        let composed = Mutex::new(compose((own, &record), &loading));
        Self {
            own: own.to_vec(),
            record,
            loading,
            composed,
        }
    }

    /// The resolver for the sheets declared by now.
    fn current(&self) -> Arc<CompositeStyleResolver> {
        let mut composed = self
            .composed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if composed.declared != self.record.declared_count() {
            *composed = compose((&self.own, &self.record), &self.loading);
        }
        Arc::clone(&composed.resolver)
    }
}

/// Loads the sheets of a module as `record` stands.
fn compose((own, record): (&[StyleSheetName], &LibraryRecord), loading: &SheetLoading) -> Composed {
    // Counted first, so that a declaration made while loading rebuilds the resolver again.
    let declared = record.declared_count();
    let styles = record.sheets_with(own);
    log_composing(&styles);
    let sheets = builtins::parsed_sheets(&styles, &loading.app_env);
    if let Some(warnings) = &loading.fonts {
        warnings.check(&sheets);
    }
    let resolver = Arc::new(CompositeStyleResolver::new(sheets));
    Composed { declared, resolver }
}

/// Logs the sheets a module's resolver is built from.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_composing(styles: &[StyleSheetName]) {
    let requested: Vec<&str> = styles.iter().map(StyleSheetName::as_str).collect();
    tracing::debug!(requested_styles = ?requested, "Creating composite style resolver for module");
}

impl StyleResolverPort for LiveStyles {
    fn resolve_style(
        &self,
        query: &ElementQuery<'_>,
        inherited: &InheritedStyle,
    ) -> (ComputedStyle, InheritedStyle) {
        self.current().resolve_style(query, inherited)
    }
}
