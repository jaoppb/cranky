//! The DDC/CI channel over the i2c device nodes, through the `ddc-i2c` crate.
use ddc::Ddc;

use crate::ports::{DdcError, DdcTransport};

/// The MCCS feature code of the luminance (brightness) control.
const BRIGHTNESS: u8 = 0x10;

/// Talks DDC/CI to the displays through `/dev/i2c-<bus>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct I2cTransport;

impl I2cTransport {
    /// A transport over the i2c devices of this machine.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

/// The DDC/CI handle on the device node of `bus`.
fn open(bus: u32) -> Result<ddc_i2c::I2cDeviceDdc, DdcError> {
    let path = format!("/dev/i2c-{bus}");
    ddc_i2c::from_i2c_device(&path).map_err(|error| DdcError::Access(format!("{path}: {error}")))
}

impl DdcTransport for I2cTransport {
    fn read(&self, bus: u32) -> Result<(u16, u16), DdcError> {
        let value = open(bus)?
            .get_vcp_feature(BRIGHTNESS)
            .map_err(|error| DdcError::Unsupported(error.to_string()))?;
        Ok((value.value(), value.maximum()))
    }

    fn write(&self, bus: u32, value: u16) -> Result<(), DdcError> {
        open(bus)?
            .set_vcp_feature(BRIGHTNESS, value)
            .map_err(|error| DdcError::Unsupported(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_bus_with_no_device_node_is_an_access_error() {
        let result = I2cTransport::new().read(u32::MAX);
        assert!(matches!(result, Err(DdcError::Access(_))));
    }
}
