//! Brightness of external monitors over DDC/CI: read once and cached, written off the runtime.
mod bus;
mod cache;
mod transport;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;

use crate::domain::Backlight;
use crate::ports::{BacklightSource, BacklightWriter, BrightnessError, DdcError, DdcTransport};
use bus::external_buses;
use cache::{DisplayCache, Reading, Worker};
pub use transport::I2cTransport;

/// What the name of a DDC/CI display starts with; the bus number follows.
pub(super) const DEVICE_PREFIX: &str = "ddc-";

/// How long a display keeps the level read from it, before it is read again to see changes made
/// on its own buttons.
const REFRESH: Duration = Duration::from_secs(60);

/// The external monitors that answer DDC/CI, as backlights under their output.
///
/// The bus is read when an output appears, now and then to catch changes made on the monitor, and
/// never in between. A write sets the level at once and reaches the monitor from a task of its
/// own, the latest value winning over those it overtook.
pub struct DdcBacklights {
    drm_dir: PathBuf,
    transport: Arc<dyn DdcTransport>,
    refresh: Duration,
    cache: Arc<Mutex<DisplayCache>>,
}

impl std::fmt::Debug for DdcBacklights {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DdcBacklights")
            .field("drm_dir", &self.drm_dir)
            .field("refresh", &self.refresh)
            .finish_non_exhaustive()
    }
}

impl DdcBacklights {
    /// The displays of the outputs `drm_dir` lists, reached through `transport`.
    #[must_use]
    pub fn new(drm_dir: impl Into<PathBuf>, transport: Arc<dyn DdcTransport>) -> Self {
        Self::refreshing(drm_dir, transport, REFRESH)
    }

    /// Like [`Self::new`], reading a display again after `refresh`.
    #[must_use]
    pub fn refreshing(
        drm_dir: impl Into<PathBuf>,
        transport: Arc<dyn DdcTransport>,
        refresh: Duration,
    ) -> Self {
        Self {
            drm_dir: drm_dir.into(),
            transport,
            refresh,
            cache: Arc::default(),
        }
    }

    /// Reads the displays that are due, off the async runtime.
    async fn refresh_due(&self) {
        let present = external_buses(&self.drm_dir);
        let due = lock(&self.cache).plan(&present, (Instant::now(), self.refresh));
        if due.is_empty() {
            return;
        }
        let transport = self.transport.clone();
        let read = tokio::task::spawn_blocking(move || read_all(&*transport, due));
        let readings = read.await.unwrap_or_default();
        record_all(&mut lock(&self.cache), readings);
    }
}

/// Keeps what each of `readings` gave, logging the displays that gave no brightness.
fn record_all(cache: &mut DisplayCache, readings: Vec<(String, u32, Reading)>) {
    for (output, bus, reading) in readings {
        if let Err(error) = &reading {
            log_unreadable(&output, bus, error);
        }
        cache.record((&output, bus, Instant::now()), reading);
    }
}

/// Reads each of `displays`, one after the other, as the bus allows one talker.
fn read_all(
    transport: &dyn DdcTransport,
    displays: Vec<(String, u32)>,
) -> Vec<(String, u32, Reading)> {
    displays
        .into_iter()
        .map(|(output, bus)| {
            let reading = transport.read(bus);
            (output, bus, reading)
        })
        .collect()
}

/// The cache, usable after a panic elsewhere.
fn lock(cache: &Mutex<DisplayCache>) -> MutexGuard<'_, DisplayCache> {
    cache.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes what is waiting for `bus` until nothing is, then frees the bus.
async fn drain(cache: Arc<Mutex<DisplayCache>>, transport: Arc<dyn DdcTransport>, bus: u32) {
    loop {
        let Some(value) = lock(&cache).take_pending(bus) else {
            return;
        };
        let writer = transport.clone();
        let outcome = tokio::task::spawn_blocking(move || writer.write(bus, value)).await;
        if let Ok(Err(error)) = outcome {
            log_write_failed(bus, &error);
            lock(&cache).invalidate(bus);
        }
    }
}

#[async_trait]
impl BacklightSource for DdcBacklights {
    async fn backlights(&self) -> Vec<Backlight> {
        self.refresh_due().await;
        lock(&self.cache).backlights()
    }

    async fn outputs(&self) -> Vec<String> {
        external_buses(&self.drm_dir)
            .into_iter()
            .map(|(output, _)| output)
            .collect()
    }
}

#[async_trait]
impl BacklightWriter for DdcBacklights {
    async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
        let bus = device
            .strip_prefix(DEVICE_PREFIX)
            .and_then(|digits| digits.parse().ok())
            .filter(|bus| lock(&self.cache).is_ready(*bus))
            .ok_or_else(|| BrightnessError::Write(format!("{device} is not a DDC/CI display")))?;
        let value = u16::try_from(level).unwrap_or(u16::MAX);
        if lock(&self.cache).request(bus, value) == Worker::Start {
            tokio::spawn(drain(self.cache.clone(), self.transport.clone(), bus));
        }
        Ok(())
    }
}

/// What to tell the user about `error`, beyond the error itself.
const fn hint(error: &DdcError) -> &'static str {
    match error {
        DdcError::Access(_) => {
            " (the user needs access to /dev/i2c-*: the i2c group and the i2c-dev module)"
        }
        DdcError::Unsupported(_) => "",
    }
}

/// Logs that the display of `output` on `bus` gave no brightness, once per display.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unreadable(output: &str, bus: u32, error: &DdcError) {
    let hint = hint(error);
    tracing::warn!("No DDC/CI brightness for {output} on i2c-{bus}: {error}{hint}");
}

/// Logs that writing the brightness to the display on `bus` failed.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_write_failed(bus: u32, error: &DdcError) {
    tracing::error!("Setting the DDC/CI brightness on i2c-{bus} failed: {error}");
}

#[cfg(test)]
mod tests;
