//! Font family validation against the fonts cosmic-text finds on the system.
use cosmic_text::FontSystem;
use cranky_config::ports::FontValidatorPort;

#[derive(Debug)]
/// Checks font family names against the fonts cosmic-text finds on the system.
pub struct CosmicFontValidatorAdapter {
    font_system: FontSystem,
}

impl CosmicFontValidatorAdapter {
    /// A validator over the fonts the system provides.
    #[must_use]
    pub fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
        }
    }
}

impl FontValidatorPort for CosmicFontValidatorAdapter {
    fn is_valid_family(&self, family: &str) -> bool {
        if family.is_empty() {
            return true;
        }

        let family_lower = family.to_lowercase();
        // cosmic-text uses its own Family enum for matches,
        // but we can query the internal database for exact family name matches.
        self.font_system.db().faces().any(|face| {
            face.families
                .iter()
                .any(|(family_name, _)| family_name.to_lowercase() == family_lower)
        })
    }
}

impl Default for CosmicFontValidatorAdapter {
    fn default() -> Self {
        Self::new()
    }
}
