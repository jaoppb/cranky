//! Shorthands for driving a module port in tests that do not care which bar it sits in.

use crate::ports::{AnyModulePort, BarView, InitContext, ModuleInitError, RenderContext};
use cranky_config::domain::{Config, ModuleConfig};
use cranky_primitives::MonitorId;
use cranky_render::vdom::domain::VNode;

/// `init` and `render` of a module port for the default bar, which is what most tests need.
pub trait ModulePortExt: AnyModulePort {
    /// Initializes the module as one of the default bar (`main`, on the top edge).
    ///
    /// # Errors
    ///
    /// Returns `ModuleInitError` if the module's initialization fails.
    fn init_in_main_bar(
        &mut self,
        config: &ModuleConfig,
        full_config: &Config,
    ) -> Result<(), ModuleInitError> {
        self.init(config, &InitContext::new(full_config, &BarView::default()))
    }

    /// Renders the module on `monitor` for the default bar.
    fn render_on(&self, monitor: &MonitorId) -> VNode {
        self.render(&RenderContext::new(monitor, &BarView::default()))
    }
}

impl<T: AnyModulePort + ?Sized> ModulePortExt for T {}
