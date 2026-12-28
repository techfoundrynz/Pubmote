//! Crypto for rustls from the RustCrypto crates: pure Rust, no C, no assembly.
//!
//! rustls does the protocol. This file only plugs in the primitives, for
//! TLS 1.3 and TLS 1.2 with ECDHE. The structure follows rustls' own `ring`
//! provider.
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;

use aes_gcm::{Aes128Gcm, Aes256Gcm};
use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{AeadInOut, KeyInit};
use hmac::{Hmac, Mac};
use p256::elliptic_curve::{Generate, sec1::ToSec1Point};
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::rand_core::{TryCryptoRng, TryRng};
use rsa::signature::hazmat::PrehashVerifier;
use rustls::crypto::cipher::{
    AeadKey, InboundOpaqueMessage, InboundPlainMessage, Iv, KeyBlockShape, MessageDecrypter,
    MessageEncrypter, NONCE_LEN, Nonce, OutboundOpaqueMessage, OutboundPlainMessage,
    PrefixedPayload, Tls12AeadAlgorithm, Tls13AeadAlgorithm, UnsupportedOperationError,
    make_tls12_aad, make_tls13_aad,
};
use rustls::crypto::tls12::PrfUsingHmac;
use rustls::crypto::tls13::HkdfUsingHmac;
use rustls::crypto::{
    ActiveKeyExchange, CipherSuiteCommon, CryptoProvider, GetRandomFailed, KeyExchangeAlgorithm,
    KeyProvider, SecureRandom, SharedSecret, SupportedKxGroup, WebPkiSupportedAlgorithms, hash,
    hmac as tls_hmac,
};
use rustls::pki_types::{
    AlgorithmIdentifier, InvalidSignature, PrivateKeyDer, SignatureVerificationAlgorithm, alg_id,
};
use rustls::{
    CipherSuite, ConnectionTrafficSecrets, ContentType, Error, NamedGroup, PeerMisbehaved,
    ProtocolVersion, SignatureScheme, SupportedCipherSuite, Tls12CipherSuite, Tls13CipherSuite,
};
use sha2::{Digest, Sha256, Sha384, Sha512};

/// The largest plaintext in one record.
const MAX_FRAGMENT_LEN: usize = 16384;
const TAG_LEN: usize = 16;

/// The provider with everything this firmware supports.
///
/// ChaCha20-Poly1305 comes first: without AES instructions it is much faster
/// than AES-GCM, and it has no lookup tables that depend on the key.
pub fn provider() -> CryptoProvider {
    let mut cipher_suites = Vec::with_capacity(9);
    cipher_suites.extend_from_slice(&[
        SupportedCipherSuite::Tls13(&TLS13_CHACHA20_POLY1305_SHA256),
        SupportedCipherSuite::Tls13(&TLS13_AES_128_GCM_SHA256),
        SupportedCipherSuite::Tls13(&TLS13_AES_256_GCM_SHA384),
        SupportedCipherSuite::Tls12(&TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256),
        SupportedCipherSuite::Tls12(&TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256),
        SupportedCipherSuite::Tls12(&TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256),
        SupportedCipherSuite::Tls12(&TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256),
        SupportedCipherSuite::Tls12(&TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384),
        SupportedCipherSuite::Tls12(&TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384),
    ]);
    let mut kx_groups: Vec<&'static dyn SupportedKxGroup> = Vec::with_capacity(3);
    kx_groups.extend_from_slice(&[&X25519, &SECP256R1, &SECP384R1]);
    CryptoProvider {
        cipher_suites,
        kx_groups,
        signature_verification_algorithms: SIGNATURE_ALGORITHMS,
        secure_random: &HwRandom,
        key_provider: &NoClientKeys,
    }
}

// ---- Random numbers ---------------------------------------------------------

/// The random source of the backend.
#[derive(Debug)]
struct HwRandom;

impl SecureRandom for HwRandom {
    fn fill(&self, buf: &mut [u8]) -> Result<(), GetRandomFailed> {
        crate::rng::fill(buf);
        Ok(())
    }
}

/// The same source for the RustCrypto crates.
struct CryptoRandom;

impl TryRng for CryptoRandom {
    type Error = core::convert::Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut b = [0; 4];
        crate::rng::fill(&mut b);
        Ok(u32::from_le_bytes(b))
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut b = [0; 8];
        crate::rng::fill(&mut b);
        Ok(u64::from_le_bytes(b))
    }
    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        crate::rng::fill(dst);
        Ok(())
    }
}
impl TryCryptoRng for CryptoRandom {}

/// The remote never signs anything: it has no client certificate.
#[derive(Debug)]
struct NoClientKeys;

impl KeyProvider for NoClientKeys {
    fn load_private_key(
        &self,
        _key: PrivateKeyDer<'static>,
    ) -> Result<Arc<dyn rustls::sign::SigningKey>, Error> {
        Err(Error::General("no client keys".into()))
    }
}

// ---- Hashes -----------------------------------------------------------------

struct Sha<D>(PhantomData<fn() -> D>);

macro_rules! sha {
    ($name:ident, $hmac:ident, $digest:ty, $algorithm:ident) => {
        static $name: Sha<$digest> = Sha(PhantomData);
        static $hmac: ShaHmac<$digest> = ShaHmac(PhantomData);
        impl hash::Hash for Sha<$digest> {
            fn start(&self) -> Box<dyn hash::Context> {
                Box::new(HashContext(<$digest>::new()))
            }
            fn hash(&self, data: &[u8]) -> hash::Output {
                hash::Output::new(&<$digest>::digest(data))
            }
            fn output_len(&self) -> usize {
                <$digest as Digest>::output_size()
            }
            fn algorithm(&self) -> hash::HashAlgorithm {
                hash::HashAlgorithm::$algorithm
            }
        }
        impl hash::Context for HashContext<$digest> {
            fn fork_finish(&self) -> hash::Output {
                hash::Output::new(&self.0.clone().finalize())
            }
            fn fork(&self) -> Box<dyn hash::Context> {
                Box::new(HashContext(self.0.clone()))
            }
            fn finish(self: Box<Self>) -> hash::Output {
                hash::Output::new(&self.0.finalize())
            }
            fn update(&mut self, data: &[u8]) {
                self.0.update(data);
            }
        }
        impl tls_hmac::Hmac for ShaHmac<$digest> {
            fn with_key(&self, key: &[u8]) -> Box<dyn tls_hmac::Key> {
                Box::new(HmacKey(
                    Hmac::<$digest>::new_from_slice(key).expect("HMAC takes any key length"),
                ))
            }
            fn hash_output_len(&self) -> usize {
                <$digest as Digest>::output_size()
            }
        }
        impl tls_hmac::Key for HmacKey<Hmac<$digest>> {
            fn sign_concat(&self, first: &[u8], middle: &[&[u8]], last: &[u8]) -> tls_hmac::Tag {
                let mut mac = self.0.clone();
                mac.update(first);
                for part in middle {
                    mac.update(part);
                }
                mac.update(last);
                tls_hmac::Tag::new(&mac.finalize().into_bytes())
            }
            fn tag_len(&self) -> usize {
                <$digest as Digest>::output_size()
            }
        }
    };
}

struct HashContext<D>(D);
struct ShaHmac<D>(PhantomData<fn() -> D>);
struct HmacKey<M>(M);

sha!(SHA256, HMAC_SHA256, Sha256, SHA256);
sha!(SHA384, HMAC_SHA384, Sha384, SHA384);

// ---- Record protection ------------------------------------------------------

/// One AEAD, usable in TLS 1.2 and 1.3. All three have a 12-byte nonce and a
/// 16-byte tag.
trait Aead: Send + Sync + Sized + 'static {
    const KEY_LEN: usize;
    /// TLS 1.2 AES-GCM sends 8 bytes of the nonce with each record.
    const EXPLICIT_NONCE: bool;
    fn new(key: &[u8]) -> Self;
    fn seal(&self, nonce: &[u8; NONCE_LEN], aad: &[u8], data: &mut [u8]) -> Option<[u8; TAG_LEN]>;
    /// Decrypts in place. False if the tag is wrong.
    fn open(&self, nonce: &[u8; NONCE_LEN], aad: &[u8], data: &mut [u8], tag: &[u8]) -> bool;
    fn secrets(key: AeadKey, iv: Iv) -> ConnectionTrafficSecrets;
}

macro_rules! aead {
    ($type:ty, $key_len:literal, $explicit:literal, $secrets:ident) => {
        impl Aead for $type {
            const KEY_LEN: usize = $key_len;
            const EXPLICIT_NONCE: bool = $explicit;
            fn new(key: &[u8]) -> Self {
                <$type as KeyInit>::new_from_slice(key).expect("rustls passes KEY_LEN bytes")
            }
            fn seal(
                &self,
                nonce: &[u8; NONCE_LEN],
                aad: &[u8],
                data: &mut [u8],
            ) -> Option<[u8; TAG_LEN]> {
                self.encrypt_inout_detached(&(*nonce).into(), aad, data.into())
                    .ok()
                    .map(Into::into)
            }
            fn open(
                &self,
                nonce: &[u8; NONCE_LEN],
                aad: &[u8],
                data: &mut [u8],
                tag: &[u8],
            ) -> bool {
                let Ok(tag) = <[u8; TAG_LEN]>::try_from(tag) else {
                    return false;
                };
                self.decrypt_inout_detached(&(*nonce).into(), aad, data.into(), &tag.into())
                    .is_ok()
            }
            fn secrets(key: AeadKey, iv: Iv) -> ConnectionTrafficSecrets {
                ConnectionTrafficSecrets::$secrets { key, iv }
            }
        }
    };
}
aead!(ChaCha20Poly1305, 32, false, Chacha20Poly1305);
aead!(Aes128Gcm, 16, true, Aes128Gcm);
aead!(Aes256Gcm, 32, true, Aes256Gcm);

struct RecordAead<A>(PhantomData<fn() -> A>);

struct Tls13Record<A> {
    aead: A,
    iv: Iv,
}

impl<A: Aead> Tls13AeadAlgorithm for RecordAead<A> {
    fn encrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageEncrypter> {
        Box::new(Tls13Record { aead: A::new(key.as_ref()), iv })
    }
    fn decrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageDecrypter> {
        Box::new(Tls13Record { aead: A::new(key.as_ref()), iv })
    }
    fn key_len(&self) -> usize {
        A::KEY_LEN
    }
    fn extract_keys(
        &self,
        key: AeadKey,
        iv: Iv,
    ) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Ok(A::secrets(key, iv))
    }
}

impl<A: Aead> MessageEncrypter for Tls13Record<A> {
    fn encrypt(
        &mut self,
        msg: OutboundPlainMessage<'_>,
        seq: u64,
    ) -> Result<OutboundOpaqueMessage, Error> {
        let total_len = self.encrypted_payload_len(msg.payload.len());
        let mut payload = PrefixedPayload::with_capacity(total_len);
        payload.extend_from_chunks(&msg.payload);
        payload.extend_from_slice(&[u8::from(msg.typ)]);
        let nonce = Nonce::new(&self.iv, seq).0;
        let tag = self
            .aead
            .seal(&nonce, &make_tls13_aad(total_len), payload.as_mut())
            .ok_or(Error::EncryptError)?;
        payload.extend_from_slice(&tag);
        // TLS 1.3 hides the record type and keeps the 1.2 version number (RFC 8446, 5.1).
        Ok(OutboundOpaqueMessage::new(
            ContentType::ApplicationData,
            ProtocolVersion::TLSv1_2,
            payload,
        ))
    }
    fn encrypted_payload_len(&self, payload_len: usize) -> usize {
        payload_len + 1 + TAG_LEN
    }
}

impl<A: Aead> MessageDecrypter for Tls13Record<A> {
    fn decrypt<'a>(
        &mut self,
        mut msg: InboundOpaqueMessage<'a>,
        seq: u64,
    ) -> Result<InboundPlainMessage<'a>, Error> {
        let payload = &mut msg.payload;
        let plain_len = payload
            .len()
            .checked_sub(TAG_LEN)
            .ok_or(Error::DecryptError)?;
        let nonce = Nonce::new(&self.iv, seq).0;
        let aad = make_tls13_aad(payload.len());
        let (data, tag) = payload.split_at_mut(plain_len);
        if !self.aead.open(&nonce, &aad, data, tag) {
            return Err(Error::DecryptError);
        }
        payload.truncate(plain_len);
        msg.into_tls13_unpadded_message()
    }
}

/// The part of the nonce sent with each TLS 1.2 AES-GCM record.
const EXPLICIT_LEN: usize = 8;

struct Tls12Record<A> {
    aead: A,
    /// Full start value. For a GCM decrypter only the first 4 bytes are used.
    iv: Iv,
}

impl<A: Aead> Tls12Record<A> {
    const EXPLICIT: usize = if A::EXPLICIT_NONCE { EXPLICIT_LEN } else { 0 };
}

/// `fixed` is 4 bytes and `explicit` 8 for GCM, 12 and 0 for ChaCha20.
fn join_iv(fixed: &[u8], explicit: &[u8]) -> Iv {
    let mut iv = [0; NONCE_LEN];
    let (head, tail) = iv.split_at_mut(fixed.len());
    head.copy_from_slice(fixed);
    tail[..explicit.len()].copy_from_slice(explicit);
    Iv::new(iv)
}

impl<A: Aead> Tls12AeadAlgorithm for RecordAead<A> {
    fn encrypter(&self, key: AeadKey, iv: &[u8], extra: &[u8]) -> Box<dyn MessageEncrypter> {
        Box::new(Tls12Record { aead: A::new(key.as_ref()), iv: join_iv(iv, extra) })
    }
    fn decrypter(&self, key: AeadKey, iv: &[u8]) -> Box<dyn MessageDecrypter> {
        Box::new(Tls12Record { aead: A::new(key.as_ref()), iv: join_iv(iv, &[]) })
    }
    fn key_block_shape(&self) -> KeyBlockShape {
        KeyBlockShape {
            enc_key_len: A::KEY_LEN,
            fixed_iv_len: NONCE_LEN - Tls12Record::<A>::EXPLICIT,
            explicit_nonce_len: Tls12Record::<A>::EXPLICIT,
        }
    }
    fn extract_keys(
        &self,
        key: AeadKey,
        iv: &[u8],
        explicit: &[u8],
    ) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Ok(A::secrets(key, join_iv(iv, explicit)))
    }
}

impl<A: Aead> MessageEncrypter for Tls12Record<A> {
    fn encrypt(
        &mut self,
        msg: OutboundPlainMessage<'_>,
        seq: u64,
    ) -> Result<OutboundOpaqueMessage, Error> {
        let total_len = self.encrypted_payload_len(msg.payload.len());
        let mut payload = PrefixedPayload::with_capacity(total_len);
        // The nonce counts up from the start value, so it never repeats for a key.
        let nonce = Nonce::new(&self.iv, seq).0;
        payload.extend_from_slice(&nonce[NONCE_LEN - Self::EXPLICIT..]);
        payload.extend_from_chunks(&msg.payload);
        let aad = make_tls12_aad(seq, msg.typ, msg.version, msg.payload.len());
        let tag = self
            .aead
            .seal(&nonce, &aad, &mut payload.as_mut()[Self::EXPLICIT..])
            .ok_or(Error::EncryptError)?;
        payload.extend_from_slice(&tag);
        Ok(OutboundOpaqueMessage::new(msg.typ, msg.version, payload))
    }
    fn encrypted_payload_len(&self, payload_len: usize) -> usize {
        Self::EXPLICIT + payload_len + TAG_LEN
    }
}

impl<A: Aead> MessageDecrypter for Tls12Record<A> {
    fn decrypt<'a>(
        &mut self,
        mut msg: InboundOpaqueMessage<'a>,
        seq: u64,
    ) -> Result<InboundPlainMessage<'a>, Error> {
        let (typ, version) = (msg.typ, msg.version);
        let payload = &mut msg.payload;
        let plain_len = payload
            .len()
            .checked_sub(Self::EXPLICIT + TAG_LEN)
            .ok_or(Error::DecryptError)?;
        // Checked before decrypting, so an oversized record costs no work.
        if plain_len > MAX_FRAGMENT_LEN {
            return Err(Error::PeerSentOversizedRecord);
        }
        let nonce = if A::EXPLICIT_NONCE {
            let mut nonce = [0; NONCE_LEN];
            let fixed = NONCE_LEN - EXPLICIT_LEN;
            nonce[..fixed].copy_from_slice(&self.iv.as_ref()[..fixed]);
            nonce[fixed..].copy_from_slice(&payload[..EXPLICIT_LEN]);
            nonce
        } else {
            Nonce::new(&self.iv, seq).0
        };
        let aad = make_tls12_aad(seq, typ, version, plain_len);
        let (data, tag) = payload[Self::EXPLICIT..].split_at_mut(plain_len);
        if !self.aead.open(&nonce, &aad, data, tag) {
            return Err(Error::DecryptError);
        }
        // rustls wants the plaintext at the start of the payload.
        payload.copy_within(Self::EXPLICIT..Self::EXPLICIT + plain_len, 0);
        payload.truncate(plain_len);
        Ok(msg.into_plain_message())
    }
}

// ---- Cipher suites ----------------------------------------------------------

/// Records per key for AES-GCM, as in rustls and RFC 8446, 5.5.
const GCM_RECORDS: u64 = 1 << 24;

macro_rules! tls13 {
    ($name:ident, $aead:ty, $hash:ident, $hmac:ident, $limit:expr) => {
        static $name: Tls13CipherSuite = Tls13CipherSuite {
            common: CipherSuiteCommon {
                suite: CipherSuite::$name,
                hash_provider: &$hash,
                confidentiality_limit: $limit,
            },
            hkdf_provider: &HkdfUsingHmac(&$hmac),
            aead_alg: &RecordAead::<$aead>(PhantomData),
            quic: None,
        };
    };
}
tls13!(TLS13_CHACHA20_POLY1305_SHA256, ChaCha20Poly1305, SHA256, HMAC_SHA256, u64::MAX);
tls13!(TLS13_AES_128_GCM_SHA256, Aes128Gcm, SHA256, HMAC_SHA256, GCM_RECORDS);
tls13!(TLS13_AES_256_GCM_SHA384, Aes256Gcm, SHA384, HMAC_SHA384, GCM_RECORDS);

macro_rules! tls12 {
    ($name:ident, $aead:ty, $hash:ident, $hmac:ident, $sign:ident, $limit:expr) => {
        static $name: Tls12CipherSuite = Tls12CipherSuite {
            common: CipherSuiteCommon {
                suite: CipherSuite::$name,
                hash_provider: &$hash,
                confidentiality_limit: $limit,
            },
            kx: KeyExchangeAlgorithm::ECDHE,
            sign: $sign,
            aead_alg: &RecordAead::<$aead>(PhantomData),
            prf_provider: &PrfUsingHmac(&$hmac),
        };
    };
}
static ECDSA_SCHEMES: &[SignatureScheme] = &[
    SignatureScheme::ECDSA_NISTP256_SHA256,
    SignatureScheme::ECDSA_NISTP384_SHA384,
];
static RSA_SCHEMES: &[SignatureScheme] = &[
    SignatureScheme::RSA_PSS_SHA256,
    SignatureScheme::RSA_PSS_SHA384,
    SignatureScheme::RSA_PSS_SHA512,
    SignatureScheme::RSA_PKCS1_SHA256,
    SignatureScheme::RSA_PKCS1_SHA384,
    SignatureScheme::RSA_PKCS1_SHA512,
];
tls12!(
    TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
    ChaCha20Poly1305,
    SHA256,
    HMAC_SHA256,
    ECDSA_SCHEMES,
    u64::MAX
);
tls12!(
    TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
    ChaCha20Poly1305,
    SHA256,
    HMAC_SHA256,
    RSA_SCHEMES,
    u64::MAX
);
tls12!(
    TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
    Aes128Gcm,
    SHA256,
    HMAC_SHA256,
    ECDSA_SCHEMES,
    GCM_RECORDS
);
tls12!(
    TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
    Aes128Gcm,
    SHA256,
    HMAC_SHA256,
    RSA_SCHEMES,
    GCM_RECORDS
);
tls12!(
    TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
    Aes256Gcm,
    SHA384,
    HMAC_SHA384,
    ECDSA_SCHEMES,
    GCM_RECORDS
);
tls12!(
    TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
    Aes256Gcm,
    SHA384,
    HMAC_SHA384,
    RSA_SCHEMES,
    GCM_RECORDS
);

// ---- Key exchange -----------------------------------------------------------

#[derive(Debug)]
struct X25519;

struct X25519Exchange {
    secret: x25519_dalek::EphemeralSecret,
    public: x25519_dalek::PublicKey,
}

impl SupportedKxGroup for X25519 {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let secret = x25519_dalek::EphemeralSecret::random_from_rng(&mut CryptoRandom);
        let public = x25519_dalek::PublicKey::from(&secret);
        Ok(Box::new(X25519Exchange { secret, public }))
    }
    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

impl ActiveKeyExchange for X25519Exchange {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let peer = <[u8; 32]>::try_from(peer).map_err(|_| PeerMisbehaved::InvalidKeyShare)?;
        let shared = self
            .secret
            .diffie_hellman(&x25519_dalek::PublicKey::from(peer));
        // A low-order point would give a secret everybody knows (RFC 8446, 7.4.2).
        if !shared.was_contributory() {
            return Err(PeerMisbehaved::InvalidKeyShare.into());
        }
        Ok(SharedSecret::from(&shared.as_bytes()[..]))
    }
    fn pub_key(&self) -> &[u8] {
        self.public.as_bytes()
    }
    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

macro_rules! nist_kx {
    ($group:ident, $exchange:ident, $curve:ident, $name:ident) => {
        #[derive(Debug)]
        struct $group;

        struct $exchange {
            secret: $curve::ecdh::EphemeralSecret,
            /// Uncompressed point.
            public: Vec<u8>,
        }

        impl SupportedKxGroup for $group {
            fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
                let secret = $curve::ecdh::EphemeralSecret::generate_from_rng(&mut CryptoRandom);
                let public = secret.public_key().to_sec1_point(false).as_bytes().to_vec();
                Ok(Box::new($exchange { secret, public }))
            }
            fn name(&self) -> NamedGroup {
                NamedGroup::$name
            }
        }

        impl ActiveKeyExchange for $exchange {
            fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
                // TLS only allows uncompressed points. `from_sec1_bytes` checks that
                // the point is on the curve and not the point at infinity.
                if peer.first() != Some(&4) {
                    return Err(PeerMisbehaved::InvalidKeyShare.into());
                }
                let peer = $curve::PublicKey::from_sec1_bytes(peer)
                    .map_err(|_| PeerMisbehaved::InvalidKeyShare)?;
                let shared = self.secret.diffie_hellman(&peer);
                Ok(SharedSecret::from(&shared.raw_secret_bytes()[..]))
            }
            fn pub_key(&self) -> &[u8] {
                &self.public
            }
            fn group(&self) -> NamedGroup {
                NamedGroup::$name
            }
        }
    };
}
nist_kx!(SECP256R1, P256Exchange, p256, secp256r1);
nist_kx!(SECP384R1, P384Exchange, p384, secp384r1);

// ---- Signatures -------------------------------------------------------------

struct Verifier {
    name: &'static str,
    key: AlgorithmIdentifier,
    signature: AlgorithmIdentifier,
    /// Public key as in the certificate, message, signature.
    verify: fn(&[u8], &[u8], &[u8]) -> bool,
}

impl fmt::Debug for Verifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl SignatureVerificationAlgorithm for Verifier {
    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        if (self.verify)(public_key, message, signature) {
            Ok(())
        } else {
            Err(InvalidSignature)
        }
    }
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        self.key
    }
    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        self.signature
    }
}

macro_rules! ecdsa {
    ($curve:ident) => {
        |key, hash, sig| {
            let (Ok(key), Ok(sig)) = (
                $curve::ecdsa::VerifyingKey::from_sec1_bytes(key),
                $curve::ecdsa::Signature::from_der(sig),
            ) else {
                return false;
            };
            key.verify_prehash(hash, &sig).is_ok()
        }
    };
}
fn p256_verify(key: &[u8], hash: &[u8], sig: &[u8]) -> bool {
    let verify: fn(&[u8], &[u8], &[u8]) -> bool = ecdsa!(p256);
    verify(key, hash, sig)
}
fn p384_verify(key: &[u8], hash: &[u8], sig: &[u8]) -> bool {
    let verify: fn(&[u8], &[u8], &[u8]) -> bool = ecdsa!(p384);
    verify(key, hash, sig)
}

/// Reads an RSA key. Below 2048 bits is refused, as in rustls and in the CA rules.
fn rsa_key(der: &[u8]) -> Option<rsa::PublicKey> {
    use rsa::traits::PublicKeyParts;
    let key = rsa::PublicKey::from_pkcs1_der(der).ok()?;
    (key.n().bit_width() >= 2048).then_some(key)
}
macro_rules! rsa_pkcs1 {
    ($digest:ty) => {
        |key, message, sig| {
            let (Some(key), Ok(sig)) = (rsa_key(key), rsa::pkcs1v15::Signature::try_from(sig))
            else {
                return false;
            };
            rsa::pkcs1v15::VerifyingKey::<$digest>::new(key)
                .verify_prehash(&<$digest>::digest(message), &sig)
                .is_ok()
        }
    };
}
/// TLS and the web PKI require a salt as long as the hash.
macro_rules! rsa_pss {
    ($digest:ty) => {
        |key, message, sig| {
            let (Some(key), Ok(sig)) = (rsa_key(key), rsa::pss::Signature::try_from(sig)) else {
                return false;
            };
            rsa::pss::VerifyingKey::<$digest>::new(key)
                .verify_prehash(&<$digest>::digest(message), &sig)
                .is_ok()
        }
    };
}

macro_rules! verifiers {
    ($($name:ident, $key:ident, $sig:ident, $verify:expr;)*) => {
        $(static $name: Verifier = Verifier {
            name: stringify!($name),
            key: alg_id::$key,
            signature: alg_id::$sig,
            verify: $verify,
        };)*
        static ALL: &[&dyn SignatureVerificationAlgorithm] = &[$(&$name),*];
    };
}
verifiers! {
    P256_SHA256, ECDSA_P256, ECDSA_SHA256, |k, m, s| p256_verify(k, &Sha256::digest(m), s);
    P256_SHA384, ECDSA_P256, ECDSA_SHA384, |k, m, s| p256_verify(k, &Sha384::digest(m), s);
    P384_SHA256, ECDSA_P384, ECDSA_SHA256, |k, m, s| p384_verify(k, &Sha256::digest(m), s);
    P384_SHA384, ECDSA_P384, ECDSA_SHA384, |k, m, s| p384_verify(k, &Sha384::digest(m), s);
    RSA_PKCS1_256, RSA_ENCRYPTION, RSA_PKCS1_SHA256, rsa_pkcs1!(Sha256);
    RSA_PKCS1_384, RSA_ENCRYPTION, RSA_PKCS1_SHA384, rsa_pkcs1!(Sha384);
    RSA_PKCS1_512, RSA_ENCRYPTION, RSA_PKCS1_SHA512, rsa_pkcs1!(Sha512);
    RSA_PSS_256, RSA_ENCRYPTION, RSA_PSS_SHA256, rsa_pss!(Sha256);
    RSA_PSS_384, RSA_ENCRYPTION, RSA_PSS_SHA384, rsa_pss!(Sha384);
    RSA_PSS_512, RSA_ENCRYPTION, RSA_PSS_SHA512, rsa_pss!(Sha512);
}

static SIGNATURE_ALGORITHMS: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: ALL,
    mapping: &[
        // TLS 1.2 tries every entry of a list, because there the scheme does not
        // fix the curve. TLS 1.3 uses only the first.
        (SignatureScheme::ECDSA_NISTP256_SHA256, &[&P256_SHA256, &P384_SHA256]),
        (SignatureScheme::ECDSA_NISTP384_SHA384, &[&P384_SHA384, &P256_SHA384]),
        (SignatureScheme::RSA_PSS_SHA256, &[&RSA_PSS_256]),
        (SignatureScheme::RSA_PSS_SHA384, &[&RSA_PSS_384]),
        (SignatureScheme::RSA_PSS_SHA512, &[&RSA_PSS_512]),
        (SignatureScheme::RSA_PKCS1_SHA256, &[&RSA_PKCS1_256]),
        (SignatureScheme::RSA_PKCS1_SHA384, &[&RSA_PKCS1_384]),
        (SignatureScheme::RSA_PKCS1_SHA512, &[&RSA_PKCS1_512]),
    ],
};
