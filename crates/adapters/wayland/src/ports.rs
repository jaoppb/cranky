//! The ports the app and the render pipelines drive the display server through, and its error.
pub use crate::domain::AppReadModel;
pub use crate::domain::{ModuleLayout, MonitorBar};
use async_trait::async_trait;
use cranky_events::signals::BarSite;
use cranky_events::state::notifications::ActivationToken;
use cranky_primitives::geometry::Size;
use tokio::sync::oneshot;

use thiserror::Error;

/// Failure in the display server connection or in drawing its surfaces.
#[derive(Error, Debug)]
pub enum DisplayServerError {
    /// The compositor connection failed, lacks a global or output the bar needs (such as `wl_shm`),
    /// or reading or dispatching its events failed.
    #[error("Display server connection failed: {reason}")]
    ConnectionFailed {
        /// The connection error, as text.
        reason: String,
    },

    /// An `std::io::Error` passed up with `?`; the Wayland adapter reports its own I/O failures as
    /// `ConnectionFailed` or `Internal`.
    #[error("I/O error: {0}")]
    InputOutput(#[from] std::io::Error),
    /// Any other failure, such as a missing bar or a shared-memory buffer that could not be
    /// created; the message says which.
    #[error("Internal error: {0}")]
    Internal(String),
}

/// A surface that keeps its size on screen until the frames of a new one are in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceWait {
    site: BarSite,
    size: Option<Size>,
}

impl SurfaceWait {
    /// A wait of the surface of `site` for `size`, `None` while only a frame has said that a size
    /// is coming.
    #[must_use]
    pub const fn new(site: BarSite, awaited: Option<Size>) -> Self {
        Self {
            site,
            size: awaited,
        }
    }

    /// The bar and output whose surface waits.
    #[must_use]
    pub const fn site(&self) -> &BarSite {
        &self.site
    }

    /// The size waited for as it will be asked of the compositor, a zero axis being one the
    /// compositor sizes.
    #[must_use]
    pub const fn size(&self) -> Option<Size> {
        self.size
    }
}

/// What the app's event loop drives the display server through: waiting for and dispatching events,
/// flushing, rendering, releasing surfaces
/// that wait to resize, and showing or hiding floating surfaces.
#[async_trait]
pub trait DisplayServerPort: Send + Sync {
    /// # Errors
    ///
    /// Returns `DisplayServerError` if waiting for display events fails.
    async fn wait_for_events(&mut self) -> Result<(), DisplayServerError>;

    /// # Errors
    ///
    /// Returns `DisplayServerError` if dispatching pending events fails.
    fn dispatch_pending(&mut self) -> Result<(), DisplayServerError>;

    /// # Errors
    ///
    /// Returns `DisplayServerError` if flushing requests to the display server fails.
    fn flush(&mut self) -> Result<(), DisplayServerError>;

    /// # Errors
    ///
    /// Returns `DisplayServerError` if rendering fails.
    fn render_all<Snd: cranky_module_runtime::ports::LayoutSender + 'static>(
        &mut self,
        read_model: &AppReadModel,
        layout_senders: &std::collections::HashMap<cranky_primitives::ModuleId, Snd>,
    ) -> Result<(), DisplayServerError>;

    /// The surfaces that wait to resize, for the app to release once their modules have painted.
    fn waiting_surfaces(&self) -> Vec<SurfaceWait>;

    /// Sends each waiting surface of `sites` its new size together with the frames painted for
    /// it, taking the frames already queued first. A site that does not wait is left as it is.
    ///
    /// # Errors
    ///
    /// Returns `DisplayServerError` if a queued frame cannot be applied.
    fn release_surfaces(&mut self, sites: &[BarSite]) -> Result<(), DisplayServerError>;

    /// # Errors
    ///
    /// Returns `DisplayServerError` if displaying the floating surface fails.
    fn show_floating_surface(
        &mut self,
        floating: cranky_render::layout_engine::domain::ShowFloating,
    ) -> Result<(), DisplayServerError>;

    /// # Errors
    ///
    /// Returns `DisplayServerError` if hiding the floating surface fails.
    fn hide_floating_surface(
        &mut self,
        kind: &cranky_render::layout_engine::domain::FloatingKind,
    ) -> Result<(), DisplayServerError>;

    /// Asks the compositor for a token another app can raise its window with, for the last click.
    /// It does not wait: the receiver resolves with the token later, and fails at once when the
    /// compositor offers none.
    fn request_activation_token(&mut self) -> oneshot::Receiver<ActivationToken>;

    /// Shows the pointer cursor `request` asks for, if the pointer is still on its surface.
    ///
    /// # Errors
    ///
    /// Returns `DisplayServerError` if sending the request fails.
    fn set_cursor(
        &mut self,
        request: &cranky_render::layout_engine::domain::CursorRequest,
    ) -> Result<(), DisplayServerError>;
}
