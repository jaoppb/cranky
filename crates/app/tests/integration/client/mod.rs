//! A second Wayland client: an ordinary window a case maps to take keyboard focus.
//!
//! It records the key events it receives. It is driven from the case's own task, one turn of its
//! event queue at a time, so it needs no thread.

pub mod focus;
pub mod state;

use crate::support::{Context, Outcome, unlinked_file, within};
use state::{Edge, KeyEvent, State};
use std::io::ErrorKind;
use tokio::io::Interest;
use tokio::net::UnixStream;
use wayland_client::backend::WaylandError;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_shm::{Format, WlShm};
use wayland_client::{Connection, EventQueue, QueueHandle};
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;

/// The `app_id` of the window, which `swaymsg -t get_tree` reports back.
pub(crate) const APP_ID: &str = "cranky-second-client";

/// Side of the square window in pixels.
const SIDE: i32 = 64;

/// Bytes per pixel of `ARGB8888`.
const BYTES_PER_PIXEL: i32 = 4;

/// The globals the window is made of.
struct Globals {
    compositor: WlCompositor,
    shm: WlShm,
    base: XdgWmBase,
}

/// A connected client, with its window once [`map`](Self::map) has run.
pub(crate) struct SecondClient {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    socket: UnixStream,
    globals: Globals,
    // Bound only so that the compositor announces the keyboard to this client.
    _seat: WlSeat,
}

impl SecondClient {
    /// Connects through the environment, as every client of the sandbox does.
    pub(crate) fn connect() -> Outcome<Self> {
        let connection = Connection::connect_to_env().context("connect the second client")?;
        let (list, queue) =
            registry_queue_init::<State>(&connection).context("list the compositor's globals")?;
        let handle = queue.handle();
        let globals = Globals {
            compositor: list
                .bind(&handle, 4..=6, ())
                .context("bind wl_compositor")?,
            shm: list.bind(&handle, 1..=1, ()).context("bind wl_shm")?,
            base: list.bind(&handle, 1..=6, ()).context("bind xdg_wm_base")?,
        };
        let seat = list.bind(&handle, 1..=7, ()).context("bind wl_seat")?;
        let socket = socket_of(&connection)?;
        Ok(Self {
            connection,
            queue,
            state: State::default(),
            socket,
            globals,
            _seat: seat,
        })
    }

    /// Maps the window: sway shows a toplevel, and focuses it, once it has a buffer.
    pub(crate) async fn map(&mut self) -> Outcome {
        let handle = self.queue.handle();
        let surface = self.globals.compositor.create_surface(&handle, ());
        let xdg = self.globals.base.get_xdg_surface(&surface, &handle, ());
        xdg.get_toplevel(&handle, ()).set_app_id(APP_ID.to_string());
        surface.commit();
        self.until("the window to be configured", State::configured)
            .await?;
        surface.attach(Some(&self.buffer(&handle)?), 0, 0);
        surface.commit();
        Ok(())
    }

    /// A zeroed shared-memory buffer the size of the window.
    fn buffer(&self, handle: &QueueHandle<State>) -> Outcome<WlBuffer> {
        let stride = SIDE.checked_mul(BYTES_PER_PIXEL).context("window stride")?;
        let size = stride.checked_mul(SIDE).context("window size")?;
        let file = unlinked_file("window", u64::try_from(size).context("window size")?)?;
        let pool = self
            .globals
            .shm
            .create_pool(std::os::fd::AsFd::as_fd(&file), size, handle, ());
        Ok(pool.create_buffer(0, SIDE, SIDE, stride, Format::Argb8888, handle, ()))
    }

    /// Waits until `done` holds of what the client has been told.
    pub(crate) async fn until(&mut self, what: &str, done: impl Fn(&State) -> bool) -> Outcome {
        within(what, self.turns_until(done)).await?
    }

    async fn turns_until(&mut self, done: impl Fn(&State) -> bool) -> Outcome {
        while !done(&self.state) {
            self.turn().await?;
        }
        Ok(())
    }

    /// One turn of the loop: send, then take whatever the compositor sent and dispatch it.
    async fn turn(&mut self) -> Outcome {
        self.queue
            .dispatch_pending(&mut self.state)
            .context("dispatch the second client's events")?;
        let _ = self.connection.flush();
        let Some(guard) = self.connection.prepare_read() else {
            return Ok(());
        };
        self.socket
            .readable()
            .await
            .context("wait for the compositor")?;
        // `try_io` forgets the readiness when the read finds nothing, which a spurious wake does;
        // that is not a failure.
        let read = self.socket.try_io(Interest::READABLE, || {
            guard.read().map(|_| ()).map_err(|error| match error {
                WaylandError::Io(error) => error,
                WaylandError::Protocol(error) => std::io::Error::other(error),
            })
        });
        match read {
            Err(error) if error.kind() != ErrorKind::WouldBlock => {
                Err(error).context("read from the compositor")
            }
            _ => Ok(()),
        }
    }

    /// The key events received so far, oldest first.
    pub(crate) fn keys(&self) -> &[KeyEvent] {
        self.state.keys()
    }

    /// Whether a key was pressed in the window.
    pub(crate) fn key_was_pressed(state: &State) -> bool {
        state.keys().iter().any(|key| key.edge == Edge::Pressed)
    }
}

/// The connection's socket, as a tokio stream to wait on. It shares its file description with the
/// connection's own, so it is only ever waited on, and read through the connection.
fn socket_of(connection: &Connection) -> Outcome<UnixStream> {
    let owned = connection
        .backend()
        .poll_fd()
        .try_clone_to_owned()
        .context("duplicate the connection socket")?;
    let stream = std::os::unix::net::UnixStream::from(owned);
    stream
        .set_nonblocking(true)
        .context("make the socket non-blocking")?;
    UnixStream::from_std(stream).context("watch the connection socket")
}
