//! The shared handles every module actor is built from: the signal hub, the surface manager, the
//! three outbound channels and the canvas factory, and the configuration modules are built with.
use super::layout::LayoutEventSender;
use crate::domain::stats::StatsTable;
use crate::ports::DynSurfaceManager;
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_render::layout_engine::domain::DisplayCommandSender;
use cranky_render::vdom::domain::UiCommandSender;
use std::sync::Arc;

/// The three channels a module actor sends through: layout events and UI commands to the app,
/// display commands to the display server.
pub struct ModuleSenders<LS, DS, US> {
    layout_events: Arc<LS>,
    display_commands: Arc<DS>,
    ui_commands: Arc<US>,
}

impl<LS, DS, US> std::fmt::Debug for ModuleSenders<LS, DS, US> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModuleSenders")
            .finish_non_exhaustive()
    }
}

impl<LS: LayoutEventSender, DS: DisplayCommandSender, US: UiCommandSender>
    ModuleSenders<LS, DS, US>
{
    /// Senders that deliver layout events, display commands and UI commands.
    #[must_use]
    pub const fn new(
        layout_events: Arc<LS>,
        display_commands: Arc<DS>,
        ui_commands: Arc<US>,
    ) -> Self {
        Self {
            layout_events,
            display_commands,
            ui_commands,
        }
    }

    /// The sender of layout events to the app.
    #[must_use]
    pub fn layout_sender(&self) -> &LS {
        self.layout_events.as_ref()
    }

    /// The sender of display commands to the display server.
    #[must_use]
    pub fn display_sender(&self) -> &DS {
        self.display_commands.as_ref()
    }

    /// The sender of UI commands to the app.
    #[must_use]
    pub fn ui_sender(&self) -> &US {
        self.ui_commands.as_ref()
    }
}

impl<LS, DS, US> Clone for ModuleSenders<LS, DS, US> {
    fn clone(&self) -> Self {
        Self {
            layout_events: Arc::clone(&self.layout_events),
            display_commands: Arc::clone(&self.display_commands),
            ui_commands: Arc::clone(&self.ui_commands),
        }
    }
}

/// What a module actor's context talks to the rest of the app through.
///
/// The signal hub it reads, the surface manager it submits its buffers to, the channels it sends
/// through, and the table of render stats every module writes into.
pub struct ModuleHandles<LS, DS, US> {
    hub: Arc<SignalHub>,
    surface_manager: DynSurfaceManager,
    senders: ModuleSenders<LS, DS, US>,
    stats: Arc<StatsTable>,
}

impl<LS, DS, US> std::fmt::Debug for ModuleHandles<LS, DS, US> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModuleHandles")
            .finish_non_exhaustive()
    }
}

impl<LS, DS, US> ModuleHandles<LS, DS, US> {
    /// Handles made of `hub`, `surface_manager` and `senders`, with an empty stats table that
    /// every clone of the handles shares.
    #[must_use]
    pub fn new(
        hub: Arc<SignalHub>,
        surface_manager: DynSurfaceManager,
        senders: ModuleSenders<LS, DS, US>,
    ) -> Self {
        Self {
            hub,
            surface_manager,
            senders,
            stats: Arc::new(StatsTable::default()),
        }
    }

    /// The signal hub modules read.
    #[must_use]
    pub const fn hub(&self) -> &Arc<SignalHub> {
        &self.hub
    }

    #[must_use]
    pub(crate) const fn surface_manager(&self) -> &DynSurfaceManager {
        &self.surface_manager
    }

    /// The channels modules send through.
    #[must_use]
    pub const fn senders(&self) -> &ModuleSenders<LS, DS, US> {
        &self.senders
    }

    /// The table of render stats, one entry per `<bar>/<module>`, which the app loop reads.
    #[must_use]
    pub const fn stats(&self) -> &Arc<StatsTable> {
        &self.stats
    }
}

impl<LS, DS, US> Clone for ModuleHandles<LS, DS, US> {
    fn clone(&self) -> Self {
        Self {
            hub: Arc::clone(&self.hub),
            surface_manager: Arc::clone(&self.surface_manager),
            senders: self.senders.clone(),
            stats: Arc::clone(&self.stats),
        }
    }
}

/// The shared handles and the canvas factory every module actor is spawned with.
pub struct ModuleRuntimeDependencies<
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> {
    handles: ModuleHandles<LS, DS, US>,
    canvas_factory: Fact,
}

impl<
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> std::fmt::Debug for ModuleRuntimeDependencies<Fact, LS, DS, US>
{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModuleRuntimeDependencies")
            .finish_non_exhaustive()
    }
}

impl<
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> ModuleRuntimeDependencies<Fact, LS, DS, US>
{
    /// Dependencies made of `handles` and `canvas_factory`.
    #[must_use]
    pub const fn new(handles: ModuleHandles<LS, DS, US>, canvas_factory: Fact) -> Self {
        Self {
            handles,
            canvas_factory,
        }
    }

    /// The hub, surface manager and channels every module actor shares.
    #[must_use]
    pub const fn handles(&self) -> &ModuleHandles<LS, DS, US> {
        &self.handles
    }

    /// The factory that makes the canvases modules paint into.
    #[must_use]
    pub const fn canvas_factory(&self) -> &Fact {
        &self.canvas_factory
    }
}

// By hand: a derive would ask the three sender types to be `Clone`, which the handles do not need.
impl<
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> Clone for ModuleRuntimeDependencies<Fact, LS, DS, US>
{
    fn clone(&self) -> Self {
        Self {
            handles: self.handles.clone(),
            canvas_factory: self.canvas_factory.clone(),
        }
    }
}

/// What a registry builds module actors from: the full configuration each module's `init()`
/// reads, and the runtime dependencies each actor is spawned with.
pub struct ModuleSetup<
    'a,
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> {
    config: &'a Config,
    deps: &'a ModuleRuntimeDependencies<Fact, LS, DS, US>,
}

impl<
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> std::fmt::Debug for ModuleSetup<'_, Fact, LS, DS, US>
{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModuleSetup")
            .finish_non_exhaustive()
    }
}

impl<
    'a,
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> ModuleSetup<'a, Fact, LS, DS, US>
{
    /// A setup that builds modules from `config` and `deps`.
    #[must_use]
    pub const fn new(
        config: &'a Config,
        deps: &'a ModuleRuntimeDependencies<Fact, LS, DS, US>,
    ) -> Self {
        Self { config, deps }
    }

    /// The configuration each module's `init()` reads.
    #[must_use]
    pub const fn config(&self) -> &'a Config {
        self.config
    }

    /// The runtime dependencies each actor is spawned with.
    #[must_use]
    pub const fn deps(&self) -> &'a ModuleRuntimeDependencies<Fact, LS, DS, US> {
        self.deps
    }
}
