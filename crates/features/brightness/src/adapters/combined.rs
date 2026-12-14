//! Puts several backlight sources behind one, and sends each write to the writer that owns it.
use std::sync::Arc;

use async_trait::async_trait;

use super::ddc::DEVICE_PREFIX;
use crate::domain::Backlight;
use crate::ports::{BacklightSource, BacklightWriter, BrightnessError};

/// The backlights and the outputs of several sources, read as one.
pub struct CombinedSource {
    sources: Vec<Arc<dyn BacklightSource>>,
}

impl std::fmt::Debug for CombinedSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CombinedSource")
            .field("sources", &self.sources.len())
            .finish_non_exhaustive()
    }
}

impl CombinedSource {
    /// A source that lists what each of `sources` lists.
    #[must_use]
    pub fn new(sources: Vec<Arc<dyn BacklightSource>>) -> Self {
        Self { sources }
    }
}

#[async_trait]
impl BacklightSource for CombinedSource {
    async fn backlights(&self) -> Vec<Backlight> {
        let mut all = Vec::new();
        for source in &self.sources {
            all.extend(source.backlights().await);
        }
        all
    }

    async fn outputs(&self) -> Vec<String> {
        let mut all = Vec::new();
        for source in &self.sources {
            all.extend(source.outputs().await);
        }
        all.sort();
        all.dedup();
        all
    }
}

/// A writer that sends the DDC/CI displays to `ddc` and every other device to `other`.
pub struct RoutingWriter {
    ddc: Arc<dyn BacklightWriter>,
    other: Arc<dyn BacklightWriter>,
}

impl std::fmt::Debug for RoutingWriter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RoutingWriter")
            .finish_non_exhaustive()
    }
}

impl RoutingWriter {
    /// A writer that gives `ddc` the devices named like a DDC/CI display and `other` the rest.
    #[must_use]
    pub fn new(ddc: Arc<dyn BacklightWriter>, other: Arc<dyn BacklightWriter>) -> Self {
        Self { ddc, other }
    }
}

#[async_trait]
impl BacklightWriter for RoutingWriter {
    async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
        if device.starts_with(DEVICE_PREFIX) {
            return self.ddc.write(device, level).await;
        }
        self.other.write(device, level).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::block_on;
    use std::sync::Mutex;

    struct Listing(Vec<Backlight>, Vec<&'static str>);

    #[async_trait]
    impl BacklightSource for Listing {
        async fn backlights(&self) -> Vec<Backlight> {
            self.0.clone()
        }
        async fn outputs(&self) -> Vec<String> {
            self.1.iter().map(ToString::to_string).collect()
        }
    }

    struct Recorder(&'static str, Arc<Mutex<Vec<String>>>);

    #[async_trait]
    impl BacklightWriter for Recorder {
        async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
            self.1
                .lock()
                .unwrap()
                .push(format!("{}:{device}={level}", self.0));
            Ok(())
        }
    }

    #[test]
    fn test_the_sources_are_read_as_one_with_each_output_once() {
        let first = Listing(vec![Backlight::new("a", 1, 2)], vec!["eDP-1", "DP-1"]);
        let second = Listing(vec![Backlight::new("ddc-5", 1, 2)], vec!["DP-1", "DP-2"]);
        let combined = CombinedSource::new(vec![Arc::new(first), Arc::new(second)]);
        let names: Vec<String> = block_on(combined.backlights())
            .iter()
            .map(|backlight| backlight.name().to_string())
            .collect();
        assert_eq!(names, ["a", "ddc-5"]);
        assert_eq!(block_on(combined.outputs()), ["DP-1", "DP-2", "eDP-1"]);
    }

    #[test]
    fn test_ddc_devices_go_to_the_ddc_writer_and_the_rest_to_the_other() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let routing = RoutingWriter::new(
            Arc::new(Recorder("ddc", log.clone())),
            Arc::new(Recorder("other", log.clone())),
        );
        block_on(routing.write("ddc-5", 30)).unwrap();
        block_on(routing.write("intel_backlight", 7)).unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            ["ddc:ddc-5=30", "other:intel_backlight=7"]
        );
    }
}
