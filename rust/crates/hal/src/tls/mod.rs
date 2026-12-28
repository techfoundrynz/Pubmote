//! TLS 1.2 and 1.3 client on top of any [`Stream`].
//!
//! rustls without `std` only has the "unbuffered" interface: it works in place on
//! buffers owned by the caller. That suits the remote, because the buffers can
//! live in PSRAM.
mod provider;
mod verify;

use crate::stream::{Stream, StreamErr};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::CStr;
use rustls::client::UnbufferedClientConnection;
use rustls::pki_types::{ServerName, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, UnbufferedStatus};
use rustls::{ClientConfig, Error};

#[doc(hidden)]
pub use provider::provider;

const TAG: &CStr = c"esp-tls";

/// Start size of the receive buffer: one full record with its overhead.
const RECORD: usize = 5 + 16384 + 2048;
/// A certificate chain can be spread over several records and is only read as a
/// whole. More than this is not a sane server.
const INCOMING_MAX: usize = 4 * RECORD;
/// Largest piece of plaintext sent in one record.
const SEND_CHUNK: usize = 4096;

/// There is no wall clock, see `verify`. rustls only asks for the time to hand it
/// to the verifier, which ignores it.
#[derive(Debug)]
struct NoClock;
impl TimeProvider for NoClock {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(core::time::Duration::ZERO))
    }
}

#[doc(hidden)]
pub fn client_config() -> Result<Arc<ClientConfig>, Error> {
    let provider = provider::provider();
    let verifier = verify::Verifier { algorithms: provider.signature_verification_algorithms };
    let mut config = ClientConfig::builder_with_details(Arc::new(provider), Arc::new(NoClock))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
        // "Dangerous" means a verifier of our own. It checks chain, usage and
        // name, but no dates.
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.resumption = rustls::client::Resumption::disabled();
    Ok(Arc::new(config))
}

pub struct TlsStream<S: Stream> {
    socket: S,
    tls: UnbufferedClientConnection,
    /// Bytes from the socket, not yet consumed by rustls: `incoming[..filled]`.
    incoming: Vec<u8>,
    filled: usize,
    outgoing: Vec<u8>,
    /// Decrypted data that did not fit into the reader's buffer.
    plain: Vec<u8>,
    plain_pos: usize,
    closed: bool,
}

/// What the connection waits for.
enum Need {
    /// Bytes from the server.
    Read,
    /// Nothing, the handshake is done and data can be sent.
    Ready,
    /// The server closed the connection.
    Closed,
}

impl<S: Stream> TlsStream<S> {
    /// Handshake with full verification of the certificate chain and of `host`.
    /// The time limit applies to each wait for the network, not to the sum.
    pub fn connect(socket: S, host: &str, timeout_ms: u32) -> Result<Self, StreamErr> {
        let new = || {
            let name = ServerName::try_from(host)
                .map_err(|_| Error::General("invalid host name".into()))?
                .to_owned();
            UnbufferedClientConnection::new(client_config()?, name)
        };
        let tls = new().map_err(|e| {
            crate::loge!(TAG, "Failed to set client configurations: {e}");
            StreamErr::Failed
        })?;
        let mut stream = TlsStream {
            socket,
            tls,
            incoming: alloc::vec![0; RECORD],
            filled: 0,
            outgoing: Vec::with_capacity(1024),
            plain: Vec::new(),
            plain_pos: 0,
            closed: false,
        };
        loop {
            match stream.advance(&[], timeout_ms)? {
                Need::Read => stream.fill(timeout_ms)?,
                Need::Ready => return Ok(stream),
                Need::Closed => return Err(StreamErr::Failed),
            }
        }
    }

    /// Lets rustls work until it needs something. Sends `data` as soon as that is
    /// possible, in which case the result is `Ready`.
    fn advance(&mut self, data: &[u8], timeout_ms: u32) -> Result<Need, StreamErr> {
        let Self { socket, tls, incoming, filled, outgoing, plain, plain_pos, .. } = self;
        loop {
            let UnbufferedStatus { mut discard, state } = tls.process_tls_records(&mut incoming[..*filled]);
            let need = match state.map_err(|e| log_error(&e)) {
                Err(e) => {
                    // rustls has queued an alert that tells the server why.
                    send_alert(tls, socket, outgoing, timeout_ms);
                    return Err(e);
                }
                Ok(ConnectionState::ReadTraffic(mut records)) => {
                    if *plain_pos == plain.len() {
                        plain.clear();
                        *plain_pos = 0;
                    }
                    while let Some(record) = records.next_record() {
                        let record = record.map_err(|e| log_error(&e))?;
                        discard += record.discard;
                        plain.extend_from_slice(record.payload);
                    }
                    None
                }
                Ok(ConnectionState::EncodeTlsData(mut state)) => {
                    append(outgoing, |buf| match state.encode(buf) {
                        Ok(len) => Ok(len),
                        Err(EncodeError::InsufficientSize(e)) => Err(Some(e.required_size)),
                        Err(_) => Err(None),
                    })?;
                    None
                }
                Ok(ConnectionState::TransmitTlsData(state)) => {
                    socket.write_all(outgoing, timeout_ms)?;
                    outgoing.clear();
                    state.done();
                    None
                }
                Ok(ConnectionState::BlockedHandshake) => Some(Need::Read),
                Ok(ConnectionState::WriteTraffic(mut state)) => {
                    if !data.is_empty() {
                        append(outgoing, |buf| match state.encrypt(data, buf) {
                            Ok(len) => Ok(len),
                            Err(EncryptError::InsufficientSize(e)) => Err(Some(e.required_size)),
                            Err(_) => Err(None),
                        })?;
                        socket.write_all(outgoing, timeout_ms)?;
                        outgoing.clear();
                    }
                    Some(Need::Ready)
                }
                Ok(ConnectionState::PeerClosed | ConnectionState::Closed) => Some(Need::Closed),
                // Early data and later additions, which a client without
                // resumption never sees.
                Ok(_) => return Err(StreamErr::Failed),
            };
            if discard > 0 {
                incoming.copy_within(discard..*filled, 0);
                *filled -= discard;
            }
            if let Some(need) = need {
                return Ok(need);
            }
        }
    }

    /// Reads more bytes from the socket.
    fn fill(&mut self, timeout_ms: u32) -> Result<(), StreamErr> {
        if self.filled == self.incoming.len() {
            if self.incoming.len() >= INCOMING_MAX {
                crate::loge!(TAG, "Handshake message too long");
                return Err(StreamErr::Failed);
            }
            self.incoming.resize(self.incoming.len() + RECORD, 0);
        }
        match self.socket.read(&mut self.incoming[self.filled..], timeout_ms)? {
            // Without the TLS close message this may be an attacker who cuts the
            // data short, so it is an error.
            0 => Err(StreamErr::Failed),
            count => {
                self.filled += count;
                Ok(())
            }
        }
    }
}

impl<S: Stream> Stream for TlsStream<S> {
    fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        while self.plain_pos == self.plain.len() {
            if self.closed {
                return Ok(0);
            }
            match self.advance(&[], timeout_ms)? {
                Need::Closed => self.closed = true,
                _ if self.plain_pos < self.plain.len() => {}
                _ => self.fill(timeout_ms)?,
            }
        }
        let count = buf.len().min(self.plain.len() - self.plain_pos);
        buf[..count].copy_from_slice(&self.plain[self.plain_pos..][..count]);
        self.plain_pos += count;
        Ok(count)
    }

    fn write(&mut self, data: &[u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        let data = &data[..data.len().min(SEND_CHUNK)];
        match self.advance(data, timeout_ms)? {
            Need::Ready => Ok(data.len()),
            _ => Err(StreamErr::Failed),
        }
    }
}

impl<S: Stream> Drop for TlsStream<S> {
    /// Says goodbye, as `mbedtls_ssl_close_notify` does. Does not wait long: the
    /// connection is given up anyway.
    fn drop(&mut self) {
        let UnbufferedStatus { state, .. } = self.tls.process_tls_records(&mut []);
        if let Ok(ConnectionState::WriteTraffic(mut state)) = state {
            self.outgoing.clear();
            let queued = append(&mut self.outgoing, |buf| match state.queue_close_notify(buf) {
                Ok(len) => Ok(len),
                Err(EncryptError::InsufficientSize(e)) => Err(Some(e.required_size)),
                Err(_) => Err(None),
            });
            if queued.is_ok() {
                let _ = self.socket.write(&self.outgoing, 0);
            }
        }
    }
}

/// Runs `write` on free space at the end of `buffer`. If it is too small, `write`
/// returns the size it needs and is run once more.
fn append(
    buffer: &mut Vec<u8>,
    mut write: impl FnMut(&mut [u8]) -> Result<usize, Option<usize>>,
) -> Result<(), StreamErr> {
    let start = buffer.len();
    buffer.resize(buffer.capacity(), 0);
    let mut result = write(&mut buffer[start..]);
    if let Err(Some(size)) = result {
        buffer.resize(start + size, 0);
        result = write(&mut buffer[start..]);
    }
    buffer.truncate(start + *result.as_ref().unwrap_or(&0));
    result.map(|_| ()).map_err(|_| StreamErr::Failed)
}

fn log_error(error: &Error) -> StreamErr {
    crate::loge!(TAG, "TLS error: {error}");
    StreamErr::Failed
}

fn send_alert<S: Stream>(
    tls: &mut UnbufferedClientConnection,
    socket: &mut S,
    outgoing: &mut Vec<u8>,
    timeout_ms: u32,
) {
    outgoing.clear();
    while let UnbufferedStatus { state: Ok(ConnectionState::EncodeTlsData(mut state)), .. } =
        tls.process_tls_records(&mut [])
    {
        let encoded = append(outgoing, |buf| match state.encode(buf) {
            Ok(len) => Ok(len),
            Err(EncodeError::InsufficientSize(e)) => Err(Some(e.required_size)),
            Err(_) => Err(None),
        });
        if encoded.is_err() {
            return;
        }
    }
    let _ = socket.write_all(outgoing, timeout_ms);
}

/// Extra trust anchors for tests with a local server. Does not exist on the
/// device: there only the public roots count.
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    use rustls::pki_types::{CertificateDer, TrustAnchor};
    use std::sync::Mutex;

    static ROOTS: Mutex<Vec<TrustAnchor<'static>>> = Mutex::new(Vec::new());

    /// Trusts this CA certificate (DER) in addition to the public roots.
    pub fn add_root(der: &[u8]) {
        let der = CertificateDer::from_slice(der);
        let anchor = webpki::anchor_from_trusted_cert(&der).expect("a CA certificate");
        ROOTS.lock().unwrap().push(anchor.to_owned());
    }
    pub fn reset() {
        ROOTS.lock().unwrap().clear();
    }
    pub(super) fn roots() -> Vec<TrustAnchor<'static>> {
        ROOTS.lock().unwrap().clone()
    }
}
