//! Servers for the tests: TLS in memory with stock rustls and ring, plain scripts, and the real network.
#![allow(dead_code, reason = "every test file uses a part")]
#![allow(deprecated, reason = "the test server needs no post-quantum key exchange")]
use pm_hal::{EspErr, EspResult};
use pm_net::stream::{Connector, Stream, StreamErr};
use pm_net::tls::TlsStream;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, date_time_ymd};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::Arc;

#[allow(unused_imports, reason = "not every test file uses it")]
pub use embassy_futures::block_on;

// ---- Certificates -----------------------------------------------------------

pub struct Ca {
    pub der: Vec<u8>,
    issuer: Issuer<'static, KeyPair>,
}
impl Ca {
    /// Valid from 2000 to 2050, signed by itself.
    pub fn root(name: &str) -> Ca {
        let key = KeyPair::generate().unwrap();
        let params = Self::params(name);
        let der = params.self_signed(&key).unwrap().der().to_vec();
        Ca { der, issuer: Issuer::new(params, key) }
    }
    pub fn intermediate(&self, name: &str) -> Ca {
        let key = KeyPair::generate().unwrap();
        let params = Self::params(name);
        let der = params.signed_by(&key, &self.issuer).unwrap().der().to_vec();
        Ca { der, issuer: Issuer::new(params, key) }
    }
    fn params(name: &str) -> CertificateParams {
        let mut params = CertificateParams::new([]).unwrap();
        params.distinguished_name.push(rcgen::DnType::CommonName, name);
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.not_before = date_time_ymd(2000, 1, 1);
        params.not_after = date_time_ymd(2050, 1, 1);
        params
    }
    pub fn sign(&self, params: CertificateParams, key: &KeyPair) -> Vec<u8> {
        params.signed_by(key, &self.issuer).unwrap().der().to_vec()
    }
    /// A server certificate for `host`, valid in these years.
    pub fn leaf(&self, host: &str, key: KeyPair, years: (i32, i32)) -> Leaf {
        let der = leaf_params(host, years).signed_by(&key, &self.issuer).unwrap().der().to_vec();
        Leaf { chain: vec![der], key }
    }
}
pub fn leaf_params(host: &str, years: (i32, i32)) -> CertificateParams {
    let mut params = CertificateParams::new([host.to_string()]).unwrap();
    params.not_before = date_time_ymd(years.0, 1, 1);
    params.not_after = date_time_ymd(years.1, 1, 1);
    params
}
pub struct Leaf {
    pub chain: Vec<Vec<u8>>,
    pub key: KeyPair,
}
impl Leaf {
    pub fn with(mut self, intermediate: &Ca) -> Leaf {
        self.chain.push(intermediate.der.clone());
        self
    }
    /// Signs a certificate for `host` with this one, which is not allowed to. Returns it with its key, and the
    /// own certificate.
    pub fn sign_as_issuer(self, own_host: &str, host: &str) -> ((Vec<u8>, KeyPair), Vec<u8>) {
        let own = self.chain[0].clone();
        let issuer = Issuer::new(leaf_params(own_host, (2020, 2040)), self.key);
        let key = KeyPair::generate().unwrap();
        let der = leaf_params(host, (2020, 2040)).signed_by(&key, &issuer).unwrap().der().to_vec();
        ((der, key), own)
    }
    pub fn config(&self) -> ServerConfig {
        self.config_with(rustls::crypto::ring::default_provider())
    }
    pub fn config_with(&self, provider: rustls::crypto::CryptoProvider) -> ServerConfig {
        let chain = self.chain.iter().map(|der| CertificateDer::from(der.clone())).collect();
        let key = PrivateKeyDer::try_from(self.key.serialize_der()).unwrap();
        ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .unwrap()
    }
}

// ---- TLS server in memory ---------------------------------------------------

type Answers = Box<dyn FnMut(&[u8]) -> Option<Answer>>;
/// The client's end of a connection to a TLS server that lives inside it.
pub struct TlsServer {
    pub conn: ServerConnection,
    /// Turns what the client sent so far into an answer. `None`: more is needed.
    answer: Answers,
    received: Vec<u8>,
    /// Encrypted bytes on their way to the client.
    wire: VecDeque<u8>,
    close: Option<Close>,
    pub error: Option<String>,
    /// Largest piece that one read returns.
    pub piece: usize,
}
pub struct Answer {
    pub data: Vec<u8>,
    pub close: Close,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Close {
    /// The connection stays open.
    No,
    /// With the TLS goodbye message.
    Clean,
    /// Only the TCP connection ends.
    Cut,
}
impl TlsServer {
    pub fn new(config: ServerConfig, answer: impl FnMut(&[u8]) -> Option<Answer> + 'static) -> TlsServer {
        TlsServer {
            conn: ServerConnection::new(Arc::new(config)).unwrap(),
            answer: Box::new(answer),
            received: Vec::new(),
            wire: VecDeque::new(),
            close: None,
            error: None,
            piece: usize::MAX,
        }
    }
    fn pump(&mut self) {
        while self.conn.wants_write() {
            let mut out = Vec::new();
            self.conn.write_tls(&mut out).unwrap();
            self.wire.extend(out);
        }
    }
}
impl Stream for TlsServer {
    async fn read(&mut self, buf: &mut [u8], _timeout_ms: u32) -> Result<usize, StreamErr> {
        self.pump();
        let count = buf.len().min(self.wire.len()).min(self.piece);
        if count == 0 {
            return if self.close.is_some_and(|c| c != Close::No) { Ok(0) } else { Err(StreamErr::Timeout) };
        }
        self.wire.read_exact(&mut buf[..count]).unwrap();
        Ok(count)
    }
    async fn write(&mut self, data: &[u8], _timeout_ms: u32) -> Result<usize, StreamErr> {
        let mut input = data;
        let count = self.conn.read_tls(&mut input).unwrap();
        if let Err(e) = self.conn.process_new_packets() {
            self.error = Some(e.to_string());
            self.pump();
            self.close = Some(Close::Cut);
            return Ok(count);
        }
        let mut plain = Vec::new();
        let _ = self.conn.reader().read_to_end(&mut plain);
        self.received.extend(&plain);
        if !plain.is_empty()
            && let Some(answer) = (self.answer)(&self.received)
        {
            self.received.clear();
            for part in answer.data.chunks(16384) {
                self.conn.writer().write_all(part).unwrap();
                self.pump();
            }
            if answer.close == Close::Clean {
                self.conn.send_close_notify();
            }
            self.close = Some(answer.close);
        }
        self.pump();
        Ok(count)
    }
}

// ---- Plain scripts ----------------------------------------------------------

/// What a scripted server does next. After the last step it closes the connection.
pub enum Step {
    Data(Vec<u8>),
    /// Sends nothing until the client's time limit.
    Stall,
    /// Breaks the connection.
    Reset,
    /// Runs when the client wants to read, before the next step.
    Run(Box<dyn FnOnce()>),
}
pub fn text(text: impl Into<String>) -> Step {
    Step::Data(text.into().into_bytes())
}
#[derive(Default)]
pub struct Log {
    /// Host, port and all bytes sent, one entry per connection.
    pub requests: Vec<(String, u16, String)>,
    pub open: usize,
    pub timeouts: Vec<u32>,
}
/// Gives out scripted connections without TLS, for tests of what is above it.
#[derive(Default)]
pub struct Script {
    connections: RefCell<VecDeque<EspResult<Vec<Step>>>>,
    pub log: Rc<RefCell<Log>>,
}
impl Script {
    pub fn new(connections: impl IntoIterator<Item = EspResult<Vec<Step>>>) -> Script {
        Script { connections: RefCell::new(connections.into_iter().collect()), log: Default::default() }
    }
}
impl Connector for Script {
    type Stream = Scripted;
    async fn connect_tls(&self, host: &str, port: u16, timeout_ms: u32) -> EspResult<Scripted> {
        let steps = self.connections.borrow_mut().pop_front().unwrap_or(Err(EspErr::HTTP_CONNECT))?;
        let mut log = self.log.borrow_mut();
        log.open += 1;
        log.timeouts.push(timeout_ms);
        log.requests.push((host.into(), port, String::new()));
        Ok(Scripted { index: log.requests.len() - 1, steps: steps.into(), log: self.log.clone() })
    }
}
pub struct Scripted {
    index: usize,
    steps: VecDeque<Step>,
    log: Rc<RefCell<Log>>,
}
impl Stream for Scripted {
    async fn read(&mut self, buf: &mut [u8], _timeout_ms: u32) -> Result<usize, StreamErr> {
        loop {
            match self.steps.pop_front() {
                None => return Ok(0),
                Some(Step::Run(run)) => run(),
                Some(Step::Stall) => return Err(StreamErr::Timeout),
                Some(Step::Reset) => {
                    // A broken connection stays broken.
                    self.steps.push_front(Step::Reset);
                    return Err(StreamErr::Failed);
                }
                Some(Step::Data(mut data)) => {
                    let count = data.len().min(buf.len());
                    buf[..count].copy_from_slice(&data[..count]);
                    data.drain(..count);
                    if !data.is_empty() {
                        self.steps.push_front(Step::Data(data));
                    }
                    if count > 0 {
                        return Ok(count);
                    }
                }
            }
        }
    }
    async fn write(&mut self, data: &[u8], _timeout_ms: u32) -> Result<usize, StreamErr> {
        self.log.borrow_mut().requests[self.index].2.push_str(&String::from_utf8_lossy(data));
        Ok(data.len())
    }
}
impl Drop for Scripted {
    fn drop(&mut self) {
        self.log.borrow_mut().open -= 1;
    }
}

// ---- Real network -----------------------------------------------------------

pub struct OsTcp(std::net::TcpStream);
pub struct RealNetwork;
fn limit(timeout_ms: u32) -> std::time::Duration {
    std::time::Duration::from_millis(timeout_ms.max(1).into())
}
fn error(error: std::io::Error) -> StreamErr {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    if matches!(error.kind(), TimedOut | WouldBlock) { StreamErr::Timeout } else { StreamErr::Failed }
}
impl Stream for OsTcp {
    async fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        self.0.set_read_timeout(Some(limit(timeout_ms))).unwrap();
        self.0.read(buf).map_err(error)
    }
    async fn write(&mut self, data: &[u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        self.0.set_write_timeout(Some(limit(timeout_ms))).unwrap();
        self.0.write(data).map_err(error)
    }
}
impl Connector for RealNetwork {
    type Stream = TlsStream<OsTcp>;
    async fn connect_tls(&self, host: &str, port: u16, timeout_ms: u32) -> EspResult<TlsStream<OsTcp>> {
        let tcp = std::net::TcpStream::connect((host, port)).map_err(|_| EspErr::HTTP_CONNECT)?;
        TlsStream::connect(OsTcp(tcp), host, timeout_ms).await.map_err(|_| EspErr::HTTP_CONNECT)
    }
}
