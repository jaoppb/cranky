//! The names of the connected outputs, read over a connection of its own that binds nothing but
//! `wl_output` globals and creates no surface.

use thiserror::Error;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{
    ConnectError, Connection, Dispatch, DispatchError, EventQueue, Proxy, QueueHandle,
};

/// The first version of `wl_output` with the `name` event.
const NAMED_VERSION: u32 = 4;

/// Why the connected outputs could not be read.
#[derive(Debug, Error)]
pub enum OutputNamesError {
    /// No compositor answers where the environment points.
    #[error("no Wayland display")]
    Connect(#[from] ConnectError),
    /// The compositor broke the protocol or closed the connection.
    #[error("Wayland protocol error: {0}")]
    Dispatch(#[from] DispatchError),
    /// Every announced output is older than the version that names it.
    #[error("the compositor names no output")]
    Unnamed,
}

/// What the registry and the outputs have told so far.
#[derive(Debug, Default)]
struct Found {
    announced: usize,
    names: Vec<String>,
}

impl Found {
    /// The names, sorted; an error when outputs were announced and none of them was named.
    fn into_names(mut self) -> Result<Vec<String>, OutputNamesError> {
        if self.announced > 0 && self.names.is_empty() {
            return Err(OutputNamesError::Unnamed);
        }
        self.names.sort_unstable();
        Ok(self.names)
    }
}

impl Dispatch<WlRegistry, ()> for Found {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _conn: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        if interface == WlOutput::interface().name {
            state.announced = state.announced.saturating_add(1);
            registry.bind::<WlOutput, _, _>(name, version.min(NAMED_VERSION), queue_handle, ());
        }
    }
}

impl Dispatch<WlOutput, ()> for Found {
    fn event(
        state: &mut Self,
        _output: &WlOutput,
        event: wl_output::Event,
        (): &(),
        _conn: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            state.names.push(name);
        }
    }
}

/// The names of the outputs connected to the display the environment names, sorted; empty when the
/// compositor has no output.
///
/// It blocks until the compositor answers, so a caller that cannot wait for ever runs it on a
/// thread of its own.
///
/// # Errors
///
/// Returns an [`OutputNamesError`] when there is no display, the protocol fails, or no announced
/// output has a name.
pub fn connected_output_names() -> Result<Vec<String>, OutputNamesError> {
    read(&Connection::connect_to_env()?)
}

/// Reads the outputs of `connection`: one roundtrip for the globals, one for their events.
fn read(connection: &Connection) -> Result<Vec<String>, OutputNamesError> {
    let mut queue: EventQueue<Found> = connection.new_event_queue();
    let _registry = connection.display().get_registry(&queue.handle(), ());
    let mut found = Found::default();
    queue.roundtrip(&mut found)?;
    queue.roundtrip(&mut found)?;
    found.into_names()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use wayland_client::backend::Backend;

    fn found(announced: usize, names: &[&str]) -> Found {
        Found {
            announced,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn test_the_names_are_sorted() {
        let names = found(2, &["HDMI-A-1", "DP-1"]).into_names().unwrap();

        assert_eq!(names, ["DP-1", "HDMI-A-1"]);
    }

    #[test]
    fn test_no_announced_output_is_an_empty_list_and_unnamed_ones_are_an_error() {
        assert_eq!(found(0, &[]).into_names().unwrap(), Vec::<String>::new());
        assert!(matches!(
            found(2, &[]).into_names(),
            Err(OutputNamesError::Unnamed)
        ));
    }

    #[test]
    fn test_a_connection_the_compositor_closed_is_a_protocol_error() {
        let (client, server) = UnixStream::pair().unwrap();
        let connection = Connection::from_backend(Backend::connect(client).unwrap());
        drop(server);

        assert!(matches!(
            read(&connection),
            Err(OutputNamesError::Dispatch(_))
        ));
    }
}
