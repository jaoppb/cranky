//! Module ports that render a fixed tree, and one that panics.

use crate::ports::{
    AnyModulePort, InitContext, ModuleInitError, RenderContext, ScriptArgs, ScriptError,
};
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_primitives::FunctionName;
use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};

/// A module port that renders a fixed tree and subscribes to fixed signals, and does nothing else.
#[derive(Debug)]
pub struct TestModulePort {
    node: VNode,
    subs: Vec<SignalKind>,
}

impl TestModulePort {
    /// A port that renders `node` and subscribes to nothing.
    #[must_use]
    pub const fn new(node: VNode) -> Self {
        Self {
            node,
            subs: Vec::new(),
        }
    }

    /// A port that renders `node` and subscribes to `subs`.
    #[must_use]
    pub const fn with_subs(node: VNode, subs: Vec<SignalKind>) -> Self {
        Self { node, subs }
    }
}

impl AnyModulePort for TestModulePort {
    fn init(
        &mut self,
        _config: &ModuleConfig,
        _ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        Ok(())
    }

    fn subscriptions(&self) -> &[SignalKind] {
        &self.subs
    }

    fn styles(&self) -> &[cranky_render::styling::domain::StyleSheetName] {
        &[]
    }

    fn try_refresh(
        &mut self,
        _hub: &SignalHub,
        _signals: &[SignalKind],
    ) -> Result<(), ScriptError> {
        Ok(())
    }

    fn try_render(&self, _ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        Ok(self.node.clone())
    }

    fn call_function_with_args(
        &mut self,
        _name: &FunctionName,
        _args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        Ok(())
    }
}

/// A module port whose `render` panics with a fixed message, for tests of what the bar does
/// about a module that dies.
#[derive(Debug)]
pub struct PanickingModulePort {
    message: &'static str,
    subs: Vec<SignalKind>,
}

impl PanickingModulePort {
    /// A port that subscribes to nothing and panics with `message` in `render`, which must not
    /// be empty.
    #[must_use]
    pub const fn new(message: &'static str) -> Self {
        Self {
            message,
            subs: Vec::new(),
        }
    }

    /// Panics with the message. `panic!` and `panic_any` are forbidden outside tests; a failed
    /// assertion is not, though it is also kept out of a function that returns a `Result`.
    fn panic(&self) {
        assert!(self.message.chars().next().is_none(), "{}", self.message);
    }
}

impl AnyModulePort for PanickingModulePort {
    fn init(
        &mut self,
        _config: &ModuleConfig,
        _ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        Ok(())
    }

    fn subscriptions(&self) -> &[SignalKind] {
        &self.subs
    }

    fn styles(&self) -> &[cranky_render::styling::domain::StyleSheetName] {
        &[]
    }

    fn try_refresh(
        &mut self,
        _hub: &SignalHub,
        _signals: &[SignalKind],
    ) -> Result<(), ScriptError> {
        Ok(())
    }

    fn try_render(&self, _ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        self.panic();
        Ok(VNode::new_rect(
            ElementSelectors::default(),
            Interactions::default(),
        ))
    }

    fn call_function_with_args(
        &mut self,
        _name: &FunctionName,
        _args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        Ok(())
    }
}
