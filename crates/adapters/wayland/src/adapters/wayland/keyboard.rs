//! Keyboard input state: the `wl_keyboard`, the surface holding keyboard
//! focus, and the key codes the current keymap maps to Escape.
//!
//! Raw key codes are not enough to recognise Esc: compositors apply layout
//! options (`caps:escape`, …) by shipping a remapped keymap, so the physical
//! key and the keysym differ. The keymap arrives as a file descriptor, which
//! is mapped privately (`read_keymap_file`, never `read`, which would move the
//! offset the compositor shares between its clients) and compiled with
//! `new_from_string`. It is then reduced to the set of Escape key codes up front,
//! because xkb handles are not `Send` and the state must live in the adapter.

use cranky_unsafe::read_keymap_file;
use std::os::fd::OwnedFd;
use wayland_client::protocol::wl_keyboard::{KeymapFormat, WlKeyboard};
use wayland_client::protocol::{wl_seat::WlSeat, wl_surface::WlSurface};
use wayland_client::{Dispatch, Proxy, QueueHandle, WEnum};
use xkbcommon::xkb;

/// evdev key codes are offset by 8 in xkb.
const EVDEV_OFFSET: u32 = 8;

/// A `wl_keyboard::Event::Keymap` as received: where the keymap is, how long
/// it is, and what it is encoded as.
#[derive(Debug)]
pub(crate) struct KeymapSource {
    format: WEnum<KeymapFormat>,
    descriptor: OwnedFd,
    size: u32,
}

impl KeymapSource {
    pub(crate) const fn new(format: WEnum<KeymapFormat>, descriptor: OwnedFd, size: u32) -> Self {
        Self {
            format,
            descriptor,
            size,
        }
    }

    /// The compiled keymap, if the format is xkb v1 and the file holds one.
    fn keymap(self) -> Option<xkb::Keymap> {
        match self.format {
            WEnum::Value(KeymapFormat::XkbV1) => read_keymap(self.descriptor, self.size),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct KeyboardInput {
    device: Option<WlKeyboard>,
    focus: Option<WlSurface>,
    /// evdev codes of every key that produces Escape in some layout or level.
    escape_codes: Vec<u32>,
}

impl KeyboardInput {
    /// The seat has a keyboard: binds a `wl_keyboard` if none is yet.
    pub(crate) fn bind<D>(&mut self, seat: &WlSeat, queue_handle: &QueueHandle<D>)
    where
        D: Dispatch<WlKeyboard, ()> + 'static,
    {
        if self.device.is_none() {
            self.device = Some(seat.get_keyboard(queue_handle, ()));
        }
    }

    /// The seat lost its keyboard: releases the bound one, if any, and
    /// forgets everything about it.
    pub(crate) fn release(&mut self) {
        let Some(device) = self.device.take() else {
            return;
        };
        if device.version() >= 3 {
            device.release();
        }
        *self = Self::default();
    }

    pub(crate) const fn focus(&self) -> Option<&WlSurface> {
        self.focus.as_ref()
    }

    pub(crate) fn set_focus(&mut self, surface: WlSurface) {
        self.focus = Some(surface);
    }

    /// Drops the focus if it is `surface`: it is being destroyed, or the
    /// compositor said the keyboard left it. A `Leave` for a surface that no
    /// longer holds focus must not clear a newer `Enter`.
    pub(crate) fn forget_focus(&mut self, surface: &WlSurface) {
        if self.focus.as_ref() == Some(surface) {
            self.focus = None;
        }
    }

    /// Replaces the keymap with the text in `descriptor`; on any failure, or for
    /// a `format` other than xkb v1 (`NoKeymap`, or one this does not know), no
    /// key is recognised until the next keymap.
    pub(crate) fn load_keymap(&mut self, source: KeymapSource) {
        self.escape_codes = source
            .keymap()
            .map_or_default(|keymap| escape_codes(&keymap));
    }

    /// Whether the evdev key `code` produces the Escape keysym.
    pub(crate) fn is_escape(&self, code: u32) -> bool {
        self.escape_codes.contains(&code)
    }
}

fn read_keymap(descriptor: OwnedFd, size: u32) -> Option<xkb::Keymap> {
    let bytes = read_keymap_file(descriptor, usize::try_from(size).ok()?).ok()?;
    // The protocol terminates the text with a NUL.
    let text = String::from_utf8(bytes)
        .ok()?
        .trim_end_matches('\0')
        .to_owned();
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::Keymap::new_from_string(
        &context,
        text,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
}

fn escape_codes(keymap: &xkb::Keymap) -> Vec<u32> {
    let (min, max) = (keymap.min_keycode().raw(), keymap.max_keycode().raw());
    (min..=max)
        .filter(|&raw| produces_escape(keymap, xkb::Keycode::new(raw)))
        .filter_map(|raw| raw.checked_sub(EVDEV_OFFSET))
        .collect()
}

/// Whether `key` produces the Escape keysym in some layout or level of `keymap`.
fn produces_escape(keymap: &xkb::Keymap, key: xkb::Keycode) -> bool {
    (0..keymap.num_layouts_for_key(key)).any(|layout| {
        (0..keymap.num_levels_for_key(key, layout)).any(|level| {
            keymap
                .key_get_syms_by_level(key, layout, level)
                .contains(&xkb::Keysym::Escape)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::wayland::tests::fixture::Fake;
    use std::sync::atomic::{AtomicU32, Ordering};

    const ESC_EVDEV: u32 = 1;
    const CAPS_EVDEV: u32 = 58;

    /// A read-only fd over `bytes`, backed by an already-unlinked temp file.
    fn fd_with(bytes: &[u8]) -> OwnedFd {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("cranky-keymap-{}-{sequence}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        OwnedFd::from(file)
    }

    /// A keymap file as a compositor would send it, built from layout
    /// `options` (e.g. `caps:escape`).
    fn keymap_fd(options: &str) -> (OwnedFd, u32) {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(
            &context,
            "",
            "",
            "us",
            "",
            Some(options.to_string()),
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .expect("us layout is available");
        let mut text = keymap
            .get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)
            .into_bytes();
        text.push(0);
        let size = u32::try_from(text.len()).unwrap();
        (fd_with(&text), size)
    }

    const XKB_V1: WEnum<KeymapFormat> = WEnum::Value(KeymapFormat::XkbV1);

    fn input_with(options: &str) -> KeyboardInput {
        let (descriptor, size) = keymap_fd(options);
        let mut input = KeyboardInput::default();
        input.load_keymap(KeymapSource::new(XKB_V1, descriptor, size));
        input
    }

    #[test]
    fn test_escape_key_is_recognised() {
        let input = input_with("");
        assert!(input.is_escape(ESC_EVDEV));
        assert!(!input.is_escape(CAPS_EVDEV));
    }

    #[test]
    fn test_remapped_escape_follows_the_keymap_not_the_physical_key() {
        let input = input_with("caps:escape");
        assert!(input.is_escape(CAPS_EVDEV));
    }

    #[test]
    fn test_no_keymap_recognises_nothing() {
        assert!(!KeyboardInput::default().is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_keyboard_capability_binds_one_device() {
        let fake = Fake::new();
        let seat = fake.seat();
        let mut input = KeyboardInput::default();
        input.bind(&seat, &fake.queue_handle);
        let first = input.device.clone().expect("keyboard bound");
        input.bind(&seat, &fake.queue_handle);
        assert_eq!(input.device, Some(first));
    }

    #[test]
    fn test_lost_keyboard_capability_forgets_everything() {
        let fake = Fake::new();
        let seat = fake.seat();
        let mut input = KeyboardInput::with_escape_code(ESC_EVDEV);
        input.bind(&seat, &fake.queue_handle);
        input.set_focus(fake.surface());
        input.release();
        assert!(input.device.is_none());
        assert!(input.focus().is_none());
        assert!(!input.is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_lost_keyboard_before_version_3_is_forgotten_without_release() {
        let fake = Fake::new();
        let registry = fake
            .connection()
            .display()
            .get_registry(&fake.queue_handle, ());
        let seat: WlSeat = registry.bind(6, 2, &fake.queue_handle, ());
        let mut input = KeyboardInput::with_escape_code(ESC_EVDEV);
        input.bind(&seat, &fake.queue_handle);
        let device = input.device.clone().expect("keyboard bound");
        fake.requests();

        input.release();

        assert!(input.device.is_none());
        assert!(!input.is_escape(ESC_EVDEV));
        // `wl_keyboard.release` is opcode 0 and only exists from version 3.
        let to_device: Vec<_> = fake
            .requests()
            .into_iter()
            .filter(|request| request.object == device.id().protocol_id())
            .collect();
        assert_eq!(to_device, Vec::new());
    }

    #[test]
    fn test_lost_capability_without_device_keeps_the_keymap() {
        let mut input = KeyboardInput::with_escape_code(ESC_EVDEV);
        input.release();
        assert!(input.is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_garbage_keymap_leaves_no_keymap() {
        let mut input = input_with("");
        input.load_keymap(KeymapSource::new(XKB_V1, fd_with(b"not a keymap\0"), 13));
        assert!(!input.is_escape(ESC_EVDEV));
    }

    /// A keymap whose fd another recipient already read to the end, as the
    /// second client of a compositor sharing one `memfd` sees it.
    fn consumed_keymap_fd(options: &str) -> (OwnedFd, u32) {
        let (descriptor, size) = keymap_fd(options);
        let mut file = std::fs::File::from(descriptor);
        std::io::Read::read_to_end(&mut file, &mut Vec::new()).unwrap();
        (OwnedFd::from(file), size)
    }

    #[test]
    fn test_keymap_is_read_from_a_descriptor_already_at_the_end() {
        let (descriptor, size) = consumed_keymap_fd("caps:escape");
        let mut input = KeyboardInput::default();
        input.load_keymap(KeymapSource::new(XKB_V1, descriptor, size));
        assert!(input.is_escape(ESC_EVDEV));
        assert!(input.is_escape(CAPS_EVDEV));
    }

    #[test]
    fn test_loading_a_keymap_leaves_the_shared_offset_where_it_was() {
        let (descriptor, size) = keymap_fd("");
        let mut peer = std::fs::File::from(descriptor.try_clone().unwrap());
        std::io::Seek::seek(&mut peer, std::io::SeekFrom::Start(7)).unwrap();
        let mut input = KeyboardInput::default();
        input.load_keymap(KeymapSource::new(XKB_V1, descriptor, size));
        assert!(input.is_escape(ESC_EVDEV));
        assert_eq!(std::io::Seek::stream_position(&mut peer).unwrap(), 7);
    }

    #[test]
    fn test_a_keymap_spanning_several_pages_loads() {
        let (descriptor, size) = keymap_fd("");
        assert!(size > 4096, "the fixture must outgrow one page");
        let mut input = KeyboardInput::default();
        input.load_keymap(KeymapSource::new(XKB_V1, descriptor, size));
        assert!(input.is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_no_keymap_format_clears_the_keymap() {
        let mut input = input_with("");
        let (descriptor, size) = keymap_fd("");
        input.load_keymap(KeymapSource::new(
            WEnum::Value(KeymapFormat::NoKeymap),
            descriptor,
            size,
        ));
        assert!(!input.is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_unknown_keymap_format_clears_the_keymap() {
        let mut input = input_with("");
        let (descriptor, size) = keymap_fd("");
        input.load_keymap(KeymapSource::new(WEnum::Unknown(99), descriptor, size));
        assert!(!input.is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_size_beyond_the_file_leaves_no_keymap() {
        let mut input = input_with("");
        let (descriptor, size) = keymap_fd("");
        input.load_keymap(KeymapSource::new(
            XKB_V1,
            descriptor,
            size.saturating_add(1),
        ));
        assert!(!input.is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_padding_nuls_after_the_keymap_are_ignored() {
        let (descriptor, size) = keymap_fd("");
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::fs::File::from(descriptor), &mut bytes).unwrap();
        bytes.extend([0; 16]);
        let padded = u32::try_from(bytes.len()).unwrap();
        assert!(padded > size);
        let mut input = KeyboardInput::default();
        input.load_keymap(KeymapSource::new(XKB_V1, fd_with(&bytes), padded));
        assert!(input.is_escape(ESC_EVDEV));
    }

    #[test]
    fn test_a_keymap_that_is_not_utf8_leaves_no_keymap() {
        let mut input = input_with("");
        input.load_keymap(KeymapSource::new(XKB_V1, fd_with(&[0xff, 0xfe, 0]), 3));
        assert!(!input.is_escape(ESC_EVDEV));
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl KeyboardInput {
        pub(crate) fn with_escape_code(code: u32) -> Self {
            Self {
                escape_codes: vec![code],
                ..Self::default()
            }
        }
    }
}
