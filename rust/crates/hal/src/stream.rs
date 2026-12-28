//! A connected byte stream: a TCP socket, TLS on top of one, or a test script.

/// Why an operation on a stream failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StreamErr {
    /// Nothing happened within the time limit. The stream stays usable.
    Timeout,
    /// The stream is broken: reset, no route, protocol error.
    Failed,
}

pub trait Stream: Send {
    /// Reads what is there, at least one byte. `Ok(0)` when the other side
    /// closed the stream properly.
    fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, StreamErr>;
    /// Writes a part of `data`, at least one byte.
    fn write(&mut self, data: &[u8], timeout_ms: u32) -> Result<usize, StreamErr>;

    fn write_all(&mut self, mut data: &[u8], timeout_ms: u32) -> Result<(), StreamErr> {
        while !data.is_empty() {
            let sent = self.write(data, timeout_ms)?;
            data = &data[sent..];
        }
        Ok(())
    }
}
