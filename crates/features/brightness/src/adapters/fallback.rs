//! Writes a level through one writer, falling back to another when it fails.
use std::sync::Arc;

use async_trait::async_trait;

use crate::ports::{BacklightWriter, BrightnessError};

/// A writer that tries `primary` and, when it fails, writes through `fallback`.
pub struct FallbackWriter {
    primary: Arc<dyn BacklightWriter>,
    fallback: Arc<dyn BacklightWriter>,
}

impl std::fmt::Debug for FallbackWriter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FallbackWriter")
            .finish_non_exhaustive()
    }
}

impl FallbackWriter {
    /// A writer that prefers `primary` and uses `fallback` when `primary` fails.
    #[must_use]
    pub fn new(primary: Arc<dyn BacklightWriter>, fallback: Arc<dyn BacklightWriter>) -> Self {
        Self { primary, fallback }
    }
}

#[async_trait]
impl BacklightWriter for FallbackWriter {
    async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
        let Err(error) = self.primary.write(device, level).await else {
            return Ok(());
        };
        log_primary_failed(device, &error);
        self.fallback.write(device, level).await
    }
}

/// Logs that the preferred writer failed and the fallback takes over.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_primary_failed(device: &str, error: &BrightnessError) {
    tracing::warn!("Setting backlight {device} failed, writing the device file instead: {error}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::block_on;
    use std::sync::Mutex;

    /// Whether a recording writer accepts its writes.
    #[derive(Clone, Copy)]
    enum Outcome {
        Accepts,
        Fails,
    }

    /// A writer that records its writes and fails when told to.
    struct Recording {
        outcome: Outcome,
        writes: Mutex<Vec<(String, u64)>>,
    }

    impl Recording {
        fn new(outcome: Outcome) -> Arc<Self> {
            Arc::new(Self {
                outcome,
                writes: Mutex::new(Vec::new()),
            })
        }

        fn writes(&self) -> Vec<(String, u64)> {
            self.writes.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl BacklightWriter for Recording {
        async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
            self.writes
                .lock()
                .unwrap()
                .push((device.to_string(), level));
            match self.outcome {
                Outcome::Accepts => Ok(()),
                Outcome::Fails => Err(BrightnessError::Login1("no session".into())),
            }
        }
    }

    #[test]
    fn test_a_working_primary_leaves_the_fallback_alone() {
        let (primary, fallback) = (
            Recording::new(Outcome::Accepts),
            Recording::new(Outcome::Accepts),
        );
        let writer = FallbackWriter::new(primary.clone(), fallback.clone());
        block_on(writer.write("bl", 7)).unwrap();
        assert_eq!(primary.writes(), [("bl".to_string(), 7)]);
        assert_eq!(fallback.writes(), Vec::<(String, u64)>::new());
    }

    #[test]
    fn test_a_failing_primary_is_logged_and_the_fallback_writes() {
        let (primary, fallback) = (
            Recording::new(Outcome::Fails),
            Recording::new(Outcome::Accepts),
        );
        let writer = FallbackWriter::new(primary, fallback.clone());
        let logs = cranky_test_utils::capture_logs(|| block_on(writer.write("bl", 7)).unwrap());
        assert!(logs.contains("Setting backlight bl failed"), "{logs}");
        assert_eq!(fallback.writes(), [("bl".to_string(), 7)]);
    }

    #[test]
    fn test_when_both_fail_the_fallback_error_is_the_result() {
        let writer = FallbackWriter::new(
            Recording::new(Outcome::Fails),
            Recording::new(Outcome::Fails),
        );
        let error = block_on(writer.write("bl", 1)).unwrap_err();
        assert!(matches!(error, BrightnessError::Login1(_)), "{error}");
    }
}
