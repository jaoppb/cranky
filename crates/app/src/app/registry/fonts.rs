//! Warns about the font families the loaded style sheets name and no installed font provides.
use cranky_config::domain::FontFamily;
use cranky_config::ports::FontValidatorPort;
use cranky_render::styling::ports::ParsedStyleSheetPort;
use std::collections::HashSet;
use std::sync::Mutex;

/// The families already looked up, so each missing one is reported once for the whole run,
/// however many sheets name it and however often they are loaded again.
pub(super) struct FontWarnings {
    validator: Box<dyn FontValidatorPort>,
    seen: Mutex<HashSet<String>>,
}

impl FontWarnings {
    pub(super) fn new(validator: Box<dyn FontValidatorPort>) -> Self {
        Self {
            validator,
            seen: Mutex::default(),
        }
    }

    /// Logs each family `sheets` name for the first time that is not installed.
    pub(super) fn check(&self, sheets: &[Box<dyn ParsedStyleSheetPort>]) {
        let named = sheets.iter().flat_map(|sheet| {
            let families = sheet.named_font_families().iter();
            families.map(move |family| (sheet.as_ref(), family))
        });
        for (sheet, family) in named {
            self.check_family(sheet, family);
        }
    }

    fn check_family(&self, sheet: &dyn ParsedStyleSheetPort, family: &FontFamily) {
        let first_seen = self
            .seen
            .lock()
            .is_ok_and(|mut seen| seen.insert(family.as_str().to_string()));
        if first_seen && !self.validator.is_valid_family(family.as_str()) {
            log_missing_family(sheet.name().as_str(), family.as_str());
        }
    }
}

/// Logs that `family`, which the sheet `stylesheet` names, has no installed face.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_missing_family(stylesheet: &str, family: &str) {
    tracing::warn!(
        stylesheet,
        family,
        "Font family is not installed; text that asks for it is drawn in another font"
    );
}
