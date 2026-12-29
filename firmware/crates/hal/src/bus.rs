//! The `embedded-hal` traits for the drivers in `pm-drivers`.
use crate::{Edge, EspErr, EspResult, Mode, Pull, gpio, i2c};
use embedded_hal::digital;
use embedded_hal_async::i2c::{Error, ErrorKind, ErrorType, I2c, Operation};

impl Error for EspErr {
    fn kind(&self) -> ErrorKind {
        ErrorKind::Other
    }
}
/// The shared I2C bus, for one driver.
pub struct I2cBus {
    /// Longest time for each transfer. Negative means forever.
    pub timeout_ms: i32,
}
impl ErrorType for I2cBus {
    type Error = EspErr;
}
impl I2c for I2cBus {
    /// One write, one read, or a write and then a read. No chip here needs more.
    async fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> EspResult {
        match operations {
            [Operation::Write(write)] => i2c::transfer(address, write, &mut [], self.timeout_ms).await,
            [Operation::Read(read)] => i2c::transfer(address, &[], read, self.timeout_ms).await,
            [Operation::Write(write), Operation::Read(read)] => {
                i2c::transfer(address, write, read, self.timeout_ms).await
            }
            _ => Err(EspErr::NOT_SUPPORTED),
        }
    }
}

/// An output pin.
pub struct Output(i32);
impl Output {
    /// Configures the pin and leaves its level as it is.
    pub fn new(pin: i32) -> EspResult<Output> {
        gpio::config(pin, Mode::Output, Pull::None, Edge::None)?;
        Ok(Output(pin))
    }
}
impl digital::ErrorType for Output {
    type Error = core::convert::Infallible;
}
impl digital::OutputPin for Output {
    fn set_low(&mut self) -> Result<(), Self::Error> {
        gpio::set_level(self.0, false);
        Ok(())
    }
    fn set_high(&mut self) -> Result<(), Self::Error> {
        gpio::set_level(self.0, true);
        Ok(())
    }
}
