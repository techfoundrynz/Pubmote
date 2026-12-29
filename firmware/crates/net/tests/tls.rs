//! The TLS client against stock rustls with ring on the server side.
#![allow(deprecated, reason = "the test server needs no post-quantum key exchange")]
mod common;
use common::*;
use pm_net::stream::{Stream, StreamErr};
use pm_net::tls::{self, TlsStream};
use rcgen::KeyPair;
use rustls::crypto::ring;
use rustls::{CipherSuite, NamedGroup};

const HOST: &str = "updates.example";
const NOW: (i32, i32) = (2020, 2040);

fn echo() -> impl FnMut(&[u8]) -> Option<Answer> + 'static {
    |request| request.ends_with(b"\n").then(|| Answer { data: request.to_vec(), close: Close::Clean })
}
fn trusted_ca() -> Ca {
    tls::fake::reset();
    let ca = Ca::root("Test root");
    tls::fake::add_root(&ca.der);
    ca
}
/// Connects, sends a line and reads the whole answer.
async fn talk(server: TlsServer, host: &str) -> Result<Vec<u8>, StreamErr> {
    let mut stream = TlsStream::connect(server, host, 5000).await?;
    stream.write_all(b"hello\n", 5000).await?;
    let mut answer = Vec::new();
    let mut buf = [0; 100];
    loop {
        match stream.read(&mut buf, 5000).await? {
            0 => return Ok(answer),
            count => answer.extend(&buf[..count]),
        }
    }
}
fn connect_error(config: rustls::ServerConfig, host: &str) -> String {
    let result = block_on(TlsStream::connect(TlsServer::new(config, echo()), host, 5000));
    assert!(matches!(result, Err(StreamErr::Failed)));
    pm_hal::fake::log::lines().into_iter().rfind(|l| l.contains("TLS error")).unwrap()
}
fn rsa_key() -> KeyPair {
    KeyPair::from_pem(include_str!("../../../tests/golden/tls/test_only_rsa.key")).unwrap()
}

#[test]
fn every_cipher_suite_with_both_key_types() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let mut seen = 0;
    for suite in ring::ALL_CIPHER_SUITES {
        let name = format!("{:?}", suite.suite());
        let key = if name.contains("_RSA_") { rsa_key() } else { KeyPair::generate().unwrap() };
        let mut provider = ring::default_provider();
        provider.cipher_suites = vec![*suite];
        let config = ca.leaf(HOST, key, NOW).config_with(provider);
        assert_eq!(block_on(talk(TlsServer::new(config, echo()), HOST)).as_deref(), Ok(&b"hello\n"[..]), "{name}");
        seen += 1;
    }
    assert_eq!(seen, 9);
}

#[test]
fn every_key_exchange_group() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    for version in [&rustls::version::TLS13, &rustls::version::TLS12] {
        for group in ring::ALL_KX_GROUPS {
            let mut provider = ring::default_provider();
            provider.kx_groups = vec![*group];
            provider.cipher_suites.retain(|s| s.version() == version);
            let config = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config_with(provider);
            let result = block_on(talk(TlsServer::new(config, echo()), HOST));
            assert_eq!(result.as_deref(), Ok(&b"hello\n"[..]), "{:?} {version:?}", group.name());
        }
    }
}

#[test]
fn every_certificate_key_type() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let p384 = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384).unwrap();
    for key in [KeyPair::generate().unwrap(), p384, rsa_key()] {
        for version in [&rustls::version::TLS13, &rustls::version::TLS12] {
            let mut provider = ring::default_provider();
            provider.cipher_suites.retain(|s| s.version() == version);
            let key = KeyPair::from_pem(&key.serialize_pem()).unwrap();
            let config = ca.leaf(HOST, key, NOW).config_with(provider);
            assert!(block_on(talk(TlsServer::new(config, echo()), HOST)).is_ok());
        }
    }
}

#[test]
fn prefers_chacha20_and_x25519() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let mut provider = ring::default_provider();
    // Stock rustls would insist on P-384 if it could.
    provider.kx_groups = vec![ring::kx_group::SECP256R1, ring::kx_group::X25519];
    let mut config = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config_with(provider);
    config.ignore_client_order = false;
    let mut server = TlsServer::new(config, echo());
    block_on(async {
        let mut stream = TlsStream::connect(&mut server, HOST, 5000).await.unwrap();
        stream.write_all(b"x\n", 5000).await.unwrap();
    });
    assert_eq!(server.conn.negotiated_cipher_suite().unwrap().suite(), CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
    assert_eq!(server.conn.negotiated_key_exchange_group().unwrap().name(), NamedGroup::X25519);
}

#[test]
fn chain_over_an_intermediate() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let middle = ca.intermediate("Test intermediate");
    let leaf = middle.leaf(HOST, KeyPair::generate().unwrap(), NOW);
    // Without the intermediate the chain has a gap.
    assert!(connect_error(leaf.config(), HOST).contains("UnknownIssuer"));
    let config = leaf.with(&middle).config();
    assert!(block_on(talk(TlsServer::new(config, echo()), HOST)).is_ok());
}

#[test]
fn expired_and_future_certificates_are_accepted() {
    // The remote has no wall clock, so dates are not checked.
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    for years in [(2001, 2002), (2045, 2046)] {
        let config = ca.leaf(HOST, KeyPair::generate().unwrap(), years).config();
        assert!(block_on(talk(TlsServer::new(config, echo()), HOST)).is_ok(), "{years:?}");
    }
}

#[test]
fn wrong_host_name_is_refused() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let config = || ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config();
    assert!(connect_error(config(), "other.example").contains("NotValidForName"));
    assert!(connect_error(config(), "sub.updates.example").contains("NotValidForName"));
    let wildcard = ca.leaf("*.updates.example", KeyPair::generate().unwrap(), NOW);
    assert!(block_on(talk(TlsServer::new(wildcard.config(), echo()), "a.updates.example")).is_ok());
    assert!(connect_error(wildcard.config(), "b.a.updates.example").contains("NotValidForName"));
}

#[test]
fn unknown_and_self_signed_certificates_are_refused() {
    let _g = pm_hal::fake::start();
    trusted_ca();
    // Same name as the trusted root, other key.
    let stranger = Ca::root("Test root");
    let error = connect_error(stranger.leaf(HOST, KeyPair::generate().unwrap(), NOW).config(), HOST);
    assert!(error.contains("BadSignature") || error.contains("UnknownIssuer"), "{error}");
    let key = KeyPair::generate().unwrap();
    let der = leaf_params(HOST, NOW).self_signed(&key).unwrap().der().to_vec();
    assert!(connect_error(Leaf { chain: vec![der], key }.config(), HOST).contains("UnknownIssuer"));
}

#[test]
fn without_a_test_root_only_public_roots_count() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    tls::fake::reset();
    let config = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config();
    assert!(connect_error(config, HOST).contains("UnknownIssuer"));
}

#[test]
fn a_leaf_cannot_sign_and_a_client_certificate_is_no_server() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let mut params = leaf_params(HOST, NOW);
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
    let key = KeyPair::generate().unwrap();
    let der = ca.sign(params, &key);
    assert!(connect_error(Leaf { chain: vec![der], key }.config(), HOST).contains("InvalidPurpose"));
    // A leaf that acts as an issuer.
    let fake_ca = ca.leaf("middle.example", KeyPair::generate().unwrap(), NOW);
    let (leaf, chain) = fake_ca.sign_as_issuer("middle.example", HOST);
    connect_error(Leaf { chain: vec![leaf.0, chain], key: leaf.1 }.config(), HOST);
}

#[test]
fn at_most_eight_intermediates() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let with_extra = |count: usize| {
        let mut leaf = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW);
        let extra = leaf_params("other.example", NOW).self_signed(&KeyPair::generate().unwrap()).unwrap();
        leaf.chain.truncate(1);
        leaf.chain.extend(vec![extra.der().to_vec(); count]);
        leaf.config()
    };
    assert!(block_on(talk(TlsServer::new(with_extra(8), echo()), HOST)).is_ok());
    assert!(connect_error(with_extra(9), HOST).contains("ApplicationVerificationFailure"));
}

#[test]
fn a_cut_connection_is_not_a_clean_end() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let config = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config();
    let server = TlsServer::new(config, |_| Some(Answer { data: b"part".to_vec(), close: Close::Cut }));
    block_on(async {
        let mut stream = TlsStream::connect(server, HOST, 5000).await.unwrap();
        stream.write_all(b"x\n", 5000).await.unwrap();
        let mut buf = [0; 100];
        assert_eq!(stream.read(&mut buf, 5000).await, Ok(4));
        assert_eq!(stream.read(&mut buf, 5000).await, Err(StreamErr::Failed));
    });
}

#[test]
fn a_silent_server_is_a_timeout_and_can_go_on() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let config = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config();
    let server =
        TlsServer::new(config, |r| r.ends_with(b"go\n").then(|| Answer { data: b"ok".to_vec(), close: Close::No }));
    block_on(async {
        let mut stream = TlsStream::connect(server, HOST, 5000).await.unwrap();
        let mut buf = [0; 100];
        stream.write_all(b"wait\n", 5000).await.unwrap();
        assert_eq!(stream.read(&mut buf, 5000).await, Err(StreamErr::Timeout));
        stream.write_all(b"go\n", 5000).await.unwrap();
        assert_eq!(stream.read(&mut buf, 5000).await, Ok(2));
    });
}

#[test]
fn large_transfers_in_small_pieces() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let data: Vec<u8> = (0..300_000u32).map(|i| ((i * 31) >> 3) as u8).collect();
    for suite in ring::ALL_CIPHER_SUITES.iter().filter(|s| !format!("{:?}", s.suite()).contains("_RSA_")) {
        let mut provider = ring::default_provider();
        provider.cipher_suites = vec![*suite];
        let config = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config_with(provider);
        let sent = data.clone();
        let mut server = TlsServer::new(config, move |_| Some(Answer { data: sent.clone(), close: Close::Clean }));
        server.piece = 1437;
        assert!(block_on(talk(server, HOST)).unwrap() == data, "{:?}", suite.suite());
    }
}

#[test]
fn damaged_records_are_refused() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    for suite in ring::ALL_CIPHER_SUITES.iter().filter(|s| !format!("{:?}", s.suite()).contains("_RSA_")) {
        let mut provider = ring::default_provider();
        provider.cipher_suites = vec![*suite];
        let config = ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config_with(provider);
        let server = TlsServer::new(config, |_| Some(Answer { data: vec![7; 100], close: Close::Clean }));
        block_on(async {
            let mut stream = TlsStream::connect(Damage { inner: server, armed: false }, HOST, 5000).await.unwrap();
            stream.write_all(b"x\n", 5000).await.unwrap();
            stream.socket_mut().armed = true;
            assert_eq!(stream.read(&mut [0; 100], 5000).await, Err(StreamErr::Failed), "{:?}", suite.suite());
        });
    }
}
/// Flips one bit of what the server sends.
struct Damage {
    inner: TlsServer,
    armed: bool,
}
impl Stream for Damage {
    async fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        let count = self.inner.read(buf, timeout_ms).await?;
        if self.armed && count > 40 {
            buf[count / 2] ^= 1;
        }
        Ok(count)
    }
    async fn write(&mut self, data: &[u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        self.inner.write(data, timeout_ms).await
    }
}

/// The server is told why, and that the connection ended on purpose.
#[test]
fn alerts_reach_the_server() {
    let _g = pm_hal::fake::start();
    let ca = trusted_ca();
    let config = || ca.leaf(HOST, KeyPair::generate().unwrap(), NOW).config();
    let mut server = TlsServer::new(config(), echo());
    assert!(block_on(TlsStream::connect(&mut server, "other.example", 5000)).is_err());
    assert_eq!(server.error.unwrap(), "received fatal alert: BadCertificate");

    // Also with an unread answer in the way.
    let mut server = TlsServer::new(config(), |_| Some(Answer { data: vec![1; 50_000], close: Close::No }));
    server.piece = 20_000;
    block_on(async {
        let mut stream = TlsStream::connect(&mut server, HOST, 5000).await.unwrap();
        stream.write_all(b"x\n", 5000).await.unwrap();
        assert_eq!(stream.read(&mut [0; 10], 5000).await, Ok(10));
        stream.finish().await;
    });
    assert!(server.conn.process_new_packets().unwrap().peer_has_closed());
}

/// On the ESP32-S3 atomics do not work in PSRAM. Blocks above 512 bytes go there,
/// so everything that rustls counts with atomics must be smaller.
#[test]
fn counted_blocks_stay_in_internal_ram() {
    // Two counters in front of the value.
    assert!(size_of::<rustls::ClientConfig>() + 2 * size_of::<usize>() <= 512, "{}", size_of::<rustls::ClientConfig>());
    assert!(size_of::<rustls::crypto::CryptoProvider>() + 2 * size_of::<usize>() <= 512);
}
