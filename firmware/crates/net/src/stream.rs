//! A connected byte stream: a TCP socket, TLS on top of one, or a test script.
use pm_hal::EspResult;

/// Why an operation on a stream failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StreamErr {
    /// Nothing happened within the time limit. The stream stays usable.
    Timeout,
    /// The stream is broken: reset, no route, protocol error.
    Failed,
}

/// Futures of these functions must run to their end; they are not made for
/// being dropped half way. The time limit does that job.
#[allow(async_fn_in_trait, reason = "each caller knows the concrete type")]
pub trait Stream {
    /// Reads what is there, at least one byte. `Ok(0)` when the other side
    /// closed the stream properly.
    async fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, StreamErr>;
    /// Writes a part of `data`, at least one byte.
    async fn write(&mut self, data: &[u8], timeout_ms: u32) -> Result<usize, StreamErr>;
    /// Says goodbye to the other side. Dropping a stream without it is allowed.
    async fn finish(&mut self) {}

    async fn write_all(&mut self, mut data: &[u8], timeout_ms: u32) -> Result<(), StreamErr> {
        while !data.is_empty() {
            let sent = self.write(data, timeout_ms).await?;
            data = &data[sent..];
        }
        Ok(())
    }
}

impl<S: Stream> Stream for &mut S {
    async fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        S::read(self, buf, timeout_ms).await
    }
    async fn write(&mut self, data: &[u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        S::write(self, data, timeout_ms).await
    }
}

/// Makes the connections of the HTTP client.
#[allow(async_fn_in_trait, reason = "each caller knows the concrete type")]
pub trait Connector {
    type Stream: Stream;
    /// Connects with TLS and checks the certificate for `host`.
    async fn connect_tls(&self, host: &str, port: u16, timeout_ms: u32) -> EspResult<Self::Stream>;
}
