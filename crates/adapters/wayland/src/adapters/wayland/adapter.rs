//! The wayland-client display server and its surface manager: the adapter that owns the connection
//! and event queue, and the cloneable handle render pipelines submit buffers through.
use super::command::SurfaceCommand;
use super::focus::spawn_focus_watcher;
use super::state::WaylandState;
use crate::ports::DisplayServerError;
use cranky_config::domain::Config;
use cranky_env::domain::AppEnvironment;
use cranky_events::signals::SignalHub;
use cranky_module_runtime::ports::{SurfaceManagerPort, SurfaceParent};
use cranky_primitives::render::ModuleFrame;
use cranky_primitives::{ModuleId, MonitorId};
use cranky_render::layout_engine::domain::DisplayCommand;
use cranky_render::vdom::domain::UiCommand;
use std::collections::HashMap;
use std::os::unix::io::AsFd;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::sync::{Arc, Mutex};
use tokio::net::UnixStream;
use wayland_client::{Connection, EventQueue};

/// Owns the Wayland connection and event queue, and serves as the app's display server.
///
/// It attaches the buffers its `WaylandSurfaceManager` queues whenever that handle wakes it through
/// `notify_rx`.
pub struct WaylandAdapter {
    pub(crate) connection: Connection,
    pub(crate) event_queue: EventQueue<WaylandState>,
    pub(crate) state: WaylandState,
    /// A duplicate of the connection's socket, registered with tokio only to
    /// learn when the connection has events to read.
    pub(crate) socket: UnixStream,
    pub(crate) pending_surfaces: Arc<Mutex<HashMap<(ModuleId, MonitorId), SurfaceCommand>>>,
    pub(crate) notify_rx: tokio::sync::mpsc::Receiver<()>,
    pub(crate) config_rx: tokio::sync::watch::Receiver<Config>,
}

impl std::fmt::Debug for WaylandAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WaylandAdapter")
            .finish_non_exhaustive()
    }
}

impl WaylandAdapter {
    /// This adapter, with `ui_tx` as where a key that dismisses a bar asks the app to hide it.
    #[must_use]
    pub fn with_ui_commands(mut self, ui_tx: tokio::sync::mpsc::Sender<UiCommand>) -> Self {
        self.state.ui_tx = Some(ui_tx);
        self
    }

    /// # Errors
    ///
    /// Returns `DisplayServerError::ConnectionFailed` if connecting to Wayland environment fails.
    pub fn new(
        hub: Arc<SignalHub>,
        command_tx: tokio::sync::mpsc::Sender<DisplayCommand>,
        app_env: Arc<AppEnvironment>,
    ) -> Result<(Self, WaylandSurfaceManager), DisplayServerError> {
        let connection = Connection::connect_to_env().map_err(|error| connection_failed(&error))?;
        let event_queue = connection.new_event_queue();
        let queue_handle = event_queue.handle();

        connection.display().get_registry(&queue_handle, ());

        let socket = readiness_socket(&connection).map_err(|error| connection_failed(&error))?;

        let config_rx = hub.config_rx();
        spawn_focus_watcher(hub.clone(), command_tx.clone());
        let state = WaylandState::new(hub, command_tx, app_env);

        let pending_surfaces = Arc::new(Mutex::new(HashMap::new()));
        let (notify_tx, notify_rx) = tokio::sync::mpsc::channel(1);

        let adapter = Self {
            connection,
            event_queue,
            state,
            socket,
            pending_surfaces: pending_surfaces.clone(),
            notify_rx,
            config_rx,
        };

        let manager = WaylandSurfaceManager {
            pending_surfaces,
            notify_tx,
        };

        Ok((adapter, manager))
    }
}

/// The connection failure `error` stands for.
pub(super) fn connection_failed(error: &impl ToString) -> DisplayServerError {
    DisplayServerError::ConnectionFailed {
        reason: error.to_string(),
    }
}

/// Duplicates the connection's socket into a tokio stream. The duplicate
/// shares the open socket, so its readiness is the connection's readiness;
/// nothing is ever read from or written to it. Making the duplicate
/// non-blocking makes the connection's socket non-blocking too, which changes
/// nothing: `wayland-backend` always reads and writes with `MSG_DONTWAIT`.
pub(super) fn readiness_socket(connection: &Connection) -> std::io::Result<UnixStream> {
    let socket = StdUnixStream::from(connection.as_fd().try_clone_to_owned()?);
    socket.set_nonblocking(true)?;
    UnixStream::from_std(socket)
}

/// The cloneable handle render pipelines submit buffers through.
///
/// It keeps only the latest buffer per module and monitor, and wakes the Wayland loop after each
/// submission.
#[derive(Clone)]
pub struct WaylandSurfaceManager {
    pub(crate) pending_surfaces: Arc<Mutex<HashMap<(ModuleId, MonitorId), SurfaceCommand>>>,
    pub(crate) notify_tx: tokio::sync::mpsc::Sender<()>,
}

impl std::fmt::Debug for WaylandSurfaceManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WaylandSurfaceManager")
            .finish_non_exhaustive()
    }
}

impl SurfaceManagerPort for WaylandSurfaceManager {
    fn submit_buffer(&self, frame: ModuleFrame) {
        self.submit_child_buffer(frame, None);
    }

    fn submit_child_buffer(&self, frame: ModuleFrame, parent: Option<SurfaceParent>) {
        {
            let mut map = self
                .pending_surfaces
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            map.insert(
                (frame.module_id(), frame.monitor_id().clone()),
                SurfaceCommand::new(frame, parent),
            );
        }
        let _ = self.notify_tx.try_send(());
    }
}
