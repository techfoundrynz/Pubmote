//! An HTTPS server behind the test router, for all names that its DNS knows. It uses the unmodified rustls.
#![allow(dead_code, reason = "every test file uses a part")]
use super::router::HOSTS;
use embassy_net::{Stack, tcp::TcpSocket};
use embassy_time::Duration;
use pm_hal::fake::exec;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, date_time_ymd};
use rustls::pki_types::PrivateKeyDer;
use rustls::{ServerConfig, ServerConnection};
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::Arc;

/// Gets the whole request, returns the whole response.
pub type Handler = Rc<dyn Fn(&str) -> Vec<u8>>;

/// A server with a certificate from a CA that the client trusts from now on.
pub fn start(stack: Stack<'static>, handler: impl Fn(&str) -> Vec<u8> + 'static) {
    let dates = |params: &mut CertificateParams| {
        (params.not_before, params.not_after) = (date_time_ymd(2020, 1, 1), date_time_ymd(2040, 1, 1));
    };
    let ca_key = KeyPair::generate().unwrap();
    let mut ca = CertificateParams::new([]).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    dates(&mut ca);
    pm_net::tls::fake::reset();
    pm_net::tls::fake::add_root(ca.self_signed(&ca_key).unwrap().der());
    let key = KeyPair::generate().unwrap();
    let mut leaf = CertificateParams::new(HOSTS.map(String::from)).unwrap();
    dates(&mut leaf);
    let leaf = leaf.signed_by(&key, &Issuer::new(ca, ca_key)).unwrap();
    #[allow(deprecated, reason = "the server offers no post-quantum key exchange, and needs none")]
    let config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![leaf.der().clone()], PrivateKeyDer::try_from(key.serialize_der()).unwrap())
        .unwrap();
    let (config, handler): (_, Handler) = (Arc::new(config), Rc::new(handler));
    // The client opens the next connection while the last one still ends.
    for _ in 0..2 {
        exec::spawn(serve(stack, config.clone(), handler.clone()));
    }
}
async fn serve(stack: Stack<'static>, config: Arc<ServerConfig>, handler: Handler) {
    let (mut rx, mut tx) = (vec![0; 16384], vec![0; 16384]);
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        if socket.accept(443).await.is_ok() {
            let _ = connection(&mut socket, ServerConnection::new(config.clone()).unwrap(), &handler).await;
        }
        socket.close();
        let _ = embassy_time::with_timeout(Duration::from_millis(500), socket.flush()).await;
        socket.abort();
        let _ = socket.flush().await;
    }
}
/// `None` when the client has gone.
async fn connection(socket: &mut TcpSocket<'_>, mut tls: ServerConnection, handler: &Handler) -> Option<()> {
    let mut request = Vec::new();
    let mut data = [0; 4096];
    loop {
        while tls.wants_write() {
            let mut out = Vec::new();
            tls.write_tls(&mut out).unwrap();
            let mut out = &out[..];
            while !out.is_empty() {
                let count = socket.write(out).await.ok()?;
                out = &out[count..];
            }
        }
        let count = socket.read(&mut data).await.ok().filter(|count| *count > 0)?;
        let mut data = &data[..count];
        while !data.is_empty() {
            tls.read_tls(&mut data).unwrap();
            tls.process_new_packets().ok()?;
        }
        let _ = tls.reader().read_to_end(&mut request);
        if request.ends_with(b"\r\n\r\n") {
            tls.set_buffer_limit(None);
            tls.writer().write_all(&handler(std::str::from_utf8(&request).unwrap())).unwrap();
            request.clear();
        }
    }
}
/// A response with a body.
pub fn ok(body: &[u8]) -> Vec<u8> {
    let mut all = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    all.extend(body);
    all
}
pub fn redirect(to: &str) -> Vec<u8> {
    format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n").into_bytes()
}
