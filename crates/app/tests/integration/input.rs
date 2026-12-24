//! Input a case injects into the headless sway.
//!
//! The sandbox has no input device (`WLR_LIBINPUT_NO_DEVICES=1`), so its seat has no pointer and
//! no keyboard, and clients are told so. [`Devices`] gives it both, as a virtual pointer and a virtual keyboard that live as long as
//! it does, so it must exist before the clients that are to receive input connect.

use crate::support::{Context, Outcome, ignore_events, unlinked_file};
use std::os::fd::AsFd;
use std::time::Instant;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::{KeyState, KeymapFormat};
use wayland_client::protocol::wl_pointer::{Axis, ButtonState};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, EventQueue};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

/// The evdev code of the left mouse button.
const BUTTON_LEFT: u32 = 0x110;

/// The evdev code of Escape, the one key of the keymap below.
pub(crate) const KEY_ESCAPE: u32 = 1;

/// A keymap of one key, Escape, on evdev code 1 (XKB keycode 9); it needs no XKB data files.
const KEYMAP: &str = "xkb_keymap {
  xkb_keycodes \"k\" { minimum = 8; maximum = 255; <ESC> = 9; };
  xkb_types \"t\" { type \"ONE_LEVEL\" { modifiers = none; map[none] = Level1; }; };
  xkb_compat \"c\" { };
  xkb_symbols \"s\" { key <ESC> { type = \"ONE_LEVEL\", symbols[Group1] = [ Escape ] }; };
};
";

/// The state of a client that only sends: nothing the compositor says is looked at.
struct Idle;

ignore_events!(Idle, (): WlSeat, ZwlrVirtualPointerManagerV1, ZwlrVirtualPointerV1);
ignore_events!(Idle, (): ZwpVirtualKeyboardManagerV1, ZwpVirtualKeyboardV1);
ignore_events!(Idle, GlobalListContents: WlRegistry);

/// A virtual pointer and a virtual keyboard on the sandbox's seat.
pub(crate) struct Devices {
    queue: EventQueue<Idle>,
    pointer: ZwlrVirtualPointerV1,
    keyboard: ZwpVirtualKeyboardV1,
    started: Instant,
    output: (u32, u32),
}

impl Devices {
    /// Creates both devices on the seat, for an output `width` by `height` pixels.
    pub(crate) fn connect(width: u32, height: u32) -> Outcome<Self> {
        let connection = Connection::connect_to_env().context("connect the input client")?;
        let (list, queue) =
            registry_queue_init::<Idle>(&connection).context("list the compositor's globals")?;
        let handle = queue.handle();
        let seat: WlSeat = list.bind(&handle, 1..=1, ()).context("bind wl_seat")?;
        let pointers: ZwlrVirtualPointerManagerV1 = list
            .bind(&handle, 1..=2, ())
            .context("bind zwlr_virtual_pointer_manager_v1")?;
        let keyboards: ZwpVirtualKeyboardManagerV1 = list
            .bind(&handle, 1..=1, ())
            .context("bind zwp_virtual_keyboard_manager_v1")?;
        let mut devices = Self {
            pointer: pointers.create_virtual_pointer(Some(&seat), &handle, ()),
            keyboard: keyboards.create_virtual_keyboard(&seat, &handle, ()),
            queue,
            started: Instant::now(),
            output: (width, height),
        };
        devices.load_keymap()?;
        devices.settle()?;
        Ok(devices)
    }

    /// Tells the compositor what the keyboard's keys are.
    fn load_keymap(&self) -> Outcome {
        let length = u32::try_from(KEYMAP.len()).context("keymap length")?;
        let mut file = unlinked_file("keymap", u64::from(length))?;
        std::io::Write::write_all(&mut file, KEYMAP.as_bytes()).context("write the keymap")?;
        self.keyboard
            .keymap(KeymapFormat::XkbV1.into(), file.as_fd(), length);
        Ok(())
    }

    /// Milliseconds since these devices were made, as the protocols timestamp events.
    fn now(&self) -> u32 {
        u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX)
    }

    /// Waits until the compositor has handled everything sent so far.
    fn settle(&mut self) -> Outcome {
        self.queue
            .roundtrip(&mut Idle)
            .map(|_| ())
            .context("wait for the compositor")
    }

    /// Puts the pointer at `x`, `y` in the output, which sends it into the surface there.
    pub(crate) fn move_pointer(&mut self, x: u32, y: u32) -> Outcome {
        let (width, height) = self.output;
        self.pointer
            .motion_absolute(self.now(), x, y, width, height);
        self.pointer.frame();
        self.settle()
    }

    /// Presses and releases the left button where the pointer is.
    pub(crate) fn click(&mut self) -> Outcome {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.pointer.button(self.now(), BUTTON_LEFT, state);
            self.pointer.frame();
        }
        self.settle()
    }

    /// Presses the left button where the pointer is and keeps it down.
    pub(crate) fn hold_button(&mut self) -> Outcome {
        self.button(ButtonState::Pressed)
    }

    /// Releases the left button held by [`Self::hold_button`].
    pub(crate) fn release_button(&mut self) -> Outcome {
        self.button(ButtonState::Released)
    }

    fn button(&mut self, state: ButtonState) -> Outcome {
        self.pointer.button(self.now(), BUTTON_LEFT, state);
        self.pointer.frame();
        self.settle()
    }

    /// Scrolls the wheel down one notch where the pointer is.
    pub(crate) fn scroll(&mut self) -> Outcome {
        self.pointer.axis(self.now(), Axis::VerticalScroll, 10.0);
        self.pointer.frame();
        self.settle()
    }

    /// Presses and releases the key with the evdev code `code`, in whatever surface has focus.
    pub(crate) fn press_key(&mut self, code: u32) -> Outcome {
        for state in [KeyState::Pressed, KeyState::Released] {
            self.keyboard.key(self.now(), code, state.into());
        }
        self.settle()
    }
}
