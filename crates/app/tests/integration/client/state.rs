//! What the second client has been told, and the protocol objects that tell it.

use crate::support::ignore_events;
use wayland_client::globals::GlobalListContents;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_keyboard::{self, KeyState, WlKeyboard};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::shell::client::xdg_wm_base::{self, XdgWmBase};

/// Whether the window may be drawn into: sway has configured it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum Configure {
    #[default]
    Pending,
    Done,
}

/// Whether the window has keyboard focus.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum Focus {
    #[default]
    Without,
    Held,
}

/// Which way a key moved.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Pressed,
    Released,
}

/// A key event the window received: the evdev code `wtype`'s keymap gave the key, and its edge.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct KeyEvent {
    pub(crate) code: u32,
    pub(crate) edge: Edge,
}

/// The facts the dispatch of the window's events leaves behind.
#[derive(Debug, Default)]
pub(crate) struct State {
    configure: Configure,
    focus: Focus,
    keys: Vec<KeyEvent>,
    keyboard: Option<WlKeyboard>,
}

impl State {
    pub(crate) const fn configured(&self) -> bool {
        matches!(self.configure, Configure::Done)
    }

    pub(crate) const fn focused(&self) -> bool {
        matches!(self.focus, Focus::Held)
    }

    pub(crate) fn keys(&self) -> &[KeyEvent] {
        &self.keys
    }
}

ignore_events!(State, (): WlCompositor, WlShm, WlShmPool, WlBuffer, WlSurface, XdgToplevel);
ignore_events!(State, GlobalListContents: WlRegistry);

impl Dispatch<XdgWmBase, ()> for State {
    fn event(
        _state: &mut Self,
        proxy: &XdgWmBase,
        event: xdg_wm_base::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            proxy.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &XdgSurface,
        event: xdg_surface::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            proxy.ack_configure(serial);
            state.configure = Configure::Done;
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &WlSeat,
        event: wl_seat::Event,
        _data: &(),
        _connection: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        if capabilities.contains(Capability::Keyboard) && state.keyboard.is_none() {
            state.keyboard = Some(proxy.get_keyboard(queue_handle, ()));
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &WlKeyboard,
        event: wl_keyboard::Event,
        _data: &(),
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { .. } => state.focus = Focus::Held,
            wl_keyboard::Event::Leave { .. } => state.focus = Focus::Without,
            wl_keyboard::Event::Key {
                key, state: edge, ..
            } => state.keys.push(KeyEvent {
                code: key,
                edge: if edge == WEnum::Value(KeyState::Pressed) {
                    Edge::Pressed
                } else {
                    Edge::Released
                },
            }),
            _ => {}
        }
    }
}
