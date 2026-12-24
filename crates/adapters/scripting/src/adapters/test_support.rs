//! Helpers the Lua and Rhai adapter tests share: a signal hub with known monitors and a marker
//! file a spawned shell command writes.
use cranky_config::domain::Config;
use cranky_events::signals::{HyprlandState, SignalHub};
use cranky_events::state::workspaces::{Monitor, MonitorName, WorkspaceId};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Scale;
use std::collections::{BTreeMap, HashMap};

/// The shipped libraries, read from the repository's `assets/lib/`.
#[derive(Debug)]
struct ShippedLibraries;

impl crate::ports::LibrarySourcePort for ShippedLibraries {
    fn library(&self, name: &str, extension: &str) -> Option<String> {
        /// The shipped library `file`.
        macro_rules! library {
            ($file:literal) => {
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../../assets/lib/",
                    $file
                ))
            };
        }
        let source = match (name, extension) {
            ("icons", "lua") => library!("icons.lua"),
            ("icons", "rhai") => library!("icons.rhai"),
            ("options", "lua") => library!("options.lua"),
            ("options", "rhai") => library!("options.rhai"),
            ("sliders", "lua") => library!("sliders.lua"),
            ("sliders", "rhai") => library!("sliders.rhai"),
            _ => return None,
        };
        Some(source.to_string())
    }
}

/// The shipped libraries for an engine with the file `extension`, for tests of the shipped
/// modules.
pub(super) fn shipped_libraries(
    extension: &'static str,
) -> crate::adapters::shared::library::Libraries {
    let source = std::sync::Arc::new(ShippedLibraries);
    crate::adapters::shared::library::Libraries::new(source, extension)
}

/// A hub with DP-1 at scale 2, focused and known to Hyprland on workspace 4, and DP-2 at scale 1.5.
pub(super) fn hub_with_monitors() -> SignalHub {
    let hub = SignalHub::new(Config::default());
    let monitors = BTreeMap::from([(
        MonitorName::new("DP-1"),
        Monitor::new(MonitorName::new("DP-1"), WorkspaceId::new(4), None),
    )]);
    let state = HyprlandState::new(BTreeMap::new(), monitors, Some(MonitorName::new("DP-1")));
    hub.hyprland_tx().send(state).unwrap();
    hub.monitor_scales_tx()
        .send(HashMap::from([
            (MonitorId::new("DP-1"), Scale::new(2.0)),
            (MonitorId::new("DP-2"), Scale::new(1.5)),
        ]))
        .unwrap();
    hub
}

/// A path no other test uses, for a file a spawned command creates; removed if it exists.
pub(super) fn marker_path(label: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "cranky-test-{label}-{}-{sequence}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

/// Whether `path` exists within five seconds, then removes it.
pub(super) fn file_appears(path: &std::path::Path) -> bool {
    for _ in 0..100 {
        if path.exists() {
            let _ = std::fs::remove_file(path);
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

/// The bus, destination, path, interface and member of `subscription`.
pub(super) fn dbus_fields(
    subscription: &cranky_dbus::domain::DBusSubscription,
) -> (cranky_dbus::domain::BusType, [Option<&str>; 4]) {
    (
        subscription.bus(),
        [
            subscription
                .destination()
                .map(cranky_dbus::domain::Destination::as_str),
            subscription.path().map(cranky_dbus::domain::Path::as_str),
            subscription
                .interface()
                .map(cranky_dbus::domain::Interface::as_str),
            subscription
                .member()
                .map(cranky_dbus::domain::Member::as_str),
        ],
    )
}

/// The fields of the full `DBus` subscription both adapters' metadata tests declare.
pub(super) const FULL_DBUS_FIELDS: (cranky_dbus::domain::BusType, [Option<&str>; 4]) = (
    cranky_dbus::domain::BusType::System,
    [
        Some("org.example.Dest"),
        Some("/org/example/Path"),
        Some("org.example.Iface"),
        Some("Changed"),
    ],
);
