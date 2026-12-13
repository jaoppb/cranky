//! The `[resolution]` table: in which order the copies of a module script are tried.

/// How the places (user directory, assets directory, binary) and the engines combine into one
/// order of candidate scripts for a module that pins no engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResolutionOrder {
    /// Each place, with every engine, before the next place (the default).
    #[default]
    LayerFirst,
    /// Every place for the preferred engine before any place of the other engine.
    EngineFirst,
}

impl ResolutionOrder {
    /// The word the TOML and `module list` use for this order.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LayerFirst => "layer-first",
            Self::EngineFirst => "engine-first",
        }
    }
}

/// The engine tried first when a module pins none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreferredEngine {
    /// Lua before Rhai (the default).
    #[default]
    Lua,
    /// Rhai before Lua.
    Rhai,
}

impl PreferredEngine {
    /// The engine name the TOML and `module list` use.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lua => "lua",
            Self::Rhai => "rhai",
        }
    }
}

/// The `[resolution]` table: the order of the candidate scripts and the engine that leads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(default)]
pub struct ResolutionConfig {
    order: ResolutionOrder,
    prefer_engine: PreferredEngine,
}

impl ResolutionConfig {
    /// A table with both keys given.
    #[must_use]
    pub const fn new(order: ResolutionOrder, prefer_engine: PreferredEngine) -> Self {
        Self {
            order,
            prefer_engine,
        }
    }

    /// How places and engines combine.
    #[must_use]
    pub const fn order(&self) -> ResolutionOrder {
        self.order
    }

    /// The engine that leads, in both orders.
    #[must_use]
    pub const fn prefer_engine(&self) -> PreferredEngine {
        self.prefer_engine
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_default_is_layer_first_with_lua_leading() {
        let config = ResolutionConfig::default();
        assert_eq!(config.order(), ResolutionOrder::LayerFirst);
        assert_eq!(config.prefer_engine(), PreferredEngine::Lua);
    }

    #[test]
    fn test_words_name_each_choice() {
        assert_eq!(ResolutionOrder::LayerFirst.as_str(), "layer-first");
        assert_eq!(ResolutionOrder::EngineFirst.as_str(), "engine-first");
        assert_eq!(PreferredEngine::Lua.as_str(), "lua");
        assert_eq!(PreferredEngine::Rhai.as_str(), "rhai");
    }
}
