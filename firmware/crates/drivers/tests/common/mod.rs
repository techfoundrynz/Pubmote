//! An I2C bus that calls a function. `None` from it is a failed transfer.
use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, Operation};

pub struct Fake<F>(pub F);
impl<F> ErrorType for Fake<F> {
    type Error = ErrorKind;
}
impl<F: FnMut(u8, &[u8], &mut [u8]) -> Option<()>> I2c for Fake<F> {
    async fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        let done = match operations {
            [Operation::Write(write), Operation::Read(read)] => self.0(address, write, read),
            [Operation::Write(write)] => self.0(address, write, &mut []),
            _ => panic!("not a register access"),
        };
        done.ok_or(ErrorKind::Other)
    }
}
