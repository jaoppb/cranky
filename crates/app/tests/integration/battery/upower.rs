//! A fake `UPower` on the private bus, which stands in for the system bus here: the daemon, its
//! batteries and the display device that totals them.

use crate::support::{Context, Outcome};
use zbus::OwnedObjectPath;
use zbus::object_server::{InterfaceRef, SignalEmitter};

pub(crate) const NAME: &str = "org.freedesktop.UPower";
const ROOT: &str = "/org/freedesktop/UPower";
pub(crate) const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
pub(crate) const BAT0: &str = "/org/freedesktop/UPower/devices/battery_BAT0";
pub(crate) const BAT1: &str = "/org/freedesktop/UPower/devices/battery_BAT1";

/// `UPower`'s `State` for a battery that is taking charge, and for one giving it away.
pub(crate) const CHARGING: u32 = 1;
pub(crate) const DISCHARGING: u32 = 2;

/// What every fake battery reports besides its charge and state: the `Type` of a battery, the
/// seconds left, the watts drawn and the health.
const BATTERY_TYPE: u32 = 2;
pub(crate) const TIME_TO_EMPTY: i64 = 5400;
pub(crate) const ENERGY_RATE: f64 = 7.5;
pub(crate) const CAPACITY: f64 = 88.0;

/// One `org.freedesktop.UPower.Device`: a battery, or the display device.
pub(crate) struct Device {
    percentage: f64,
    state: u32,
    present: Presence,
    kind: u32,
    time_to_empty: i64,
    energy_rate: f64,
    capacity: f64,
}

impl Device {
    /// A battery in its bay at `percentage` percent, in the `UPower` `state`.
    const fn battery(percentage: f64, state: u32) -> Self {
        Self {
            percentage,
            state,
            present: Presence::InBay,
            kind: BATTERY_TYPE,
            time_to_empty: TIME_TO_EMPTY,
            energy_rate: ENERGY_RATE,
            capacity: CAPACITY,
        }
    }
}

/// Whether the battery is in its bay. The fake's batteries always are.
#[derive(Clone, Copy)]
enum Presence {
    /// `IsPresent` is true.
    InBay,
}

#[zbus::interface(name = "org.freedesktop.UPower.Device")]
impl Device {
    #[zbus(property, name = "Type")]
    const fn kind(&self) -> u32 {
        self.kind
    }

    #[zbus(property)]
    const fn is_present(&self) -> bool {
        matches!(self.present, Presence::InBay)
    }

    #[zbus(property)]
    const fn percentage(&self) -> f64 {
        self.percentage
    }

    #[zbus(property)]
    const fn state(&self) -> u32 {
        self.state
    }

    #[zbus(property)]
    const fn time_to_empty(&self) -> i64 {
        self.time_to_empty
    }

    #[zbus(property)]
    const fn energy_rate(&self) -> f64 {
        self.energy_rate
    }

    #[zbus(property)]
    const fn capacity(&self) -> f64 {
        self.capacity
    }
}

/// The `org.freedesktop.UPower` object that lists the devices.
struct Daemon {
    devices: Vec<OwnedObjectPath>,
}

#[zbus::interface(name = "org.freedesktop.UPower")]
impl Daemon {
    /// Replies with the object path of every battery.
    fn enumerate_devices(&self) -> Vec<OwnedObjectPath> {
        self.devices.clone()
    }

    #[zbus(signal)]
    async fn device_added(emitter: &SignalEmitter<'_>, device: OwnedObjectPath)
    -> zbus::Result<()>;
}

/// The fake's own connection to the private bus, owning [`NAME`].
pub(crate) struct UPowerService {
    connection: zbus::Connection,
}

fn path(text: &str) -> Outcome<OwnedObjectPath> {
    OwnedObjectPath::try_from(text).context("upower: object path")
}

impl UPowerService {
    /// `UPower` with one battery, `BAT0`, at `percentage` percent and discharging.
    pub(crate) async fn start(percentage: f64) -> Outcome<Self> {
        let device = || Device::battery(percentage, DISCHARGING);
        let daemon = Daemon {
            devices: vec![path(BAT0)?],
        };
        let connection = zbus::connection::Builder::session()
            .name(NAME)
            .serve_at(ROOT, daemon)
            .serve_at(DISPLAY, device())
            .serve_at(BAT0, device())
            .build()
            .await
            .context("upower: connect")?;
        Ok(Self { connection })
    }

    async fn device(&self, object: &str) -> Outcome<InterfaceRef<Device>> {
        self.connection
            .object_server()
            .interface::<_, Device>(object)
            .await
            .context("upower: device")
    }

    /// Sets the charge of `object` and emits the matching `PropertiesChanged`.
    async fn set_charge(&self, object: &str, percentage: f64) -> Outcome {
        let device = self.device(object).await?;
        let mut state = device.get_mut().await;
        state.percentage = percentage;
        state
            .percentage_changed(device.signal_emitter())
            .await
            .context("upower: emit PropertiesChanged")
    }

    /// Lowers the charge of the battery and of the display device to `percentage`.
    pub(crate) async fn discharge_to(&self, percentage: f64) -> Outcome {
        self.set_charge(BAT0, percentage).await?;
        self.set_charge(DISPLAY, percentage).await
    }

    /// Plugs `BAT1` in, charging at `percentage` percent, and announces it.
    pub(crate) async fn plug_in_second_battery(&self, percentage: f64) -> Outcome {
        let second = Device::battery(percentage, CHARGING);
        let server = self.connection.object_server();
        server
            .at(BAT1, second)
            .await
            .context("upower: serve BAT1")?;
        let root = server
            .interface::<_, Daemon>(ROOT)
            .await
            .context("upower: daemon")?;
        root.get_mut().await.devices.push(path(BAT1)?);
        Daemon::device_added(root.signal_emitter(), path(BAT1)?)
            .await
            .context("upower: emit DeviceAdded")
    }
}
