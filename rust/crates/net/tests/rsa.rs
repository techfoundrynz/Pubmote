//! Our RSA signature check against the `rsa` crate, with good and with purposely bad signatures.
use pm_net::tls::rsa::{verify_pkcs1, verify_pss};
use rsa::pkcs1::{DecodeRsaPublicKey, EncodeRsaPublicKey};
use rsa::rand_core::{Infallible, TryCryptoRng, TryRng};
use rsa::signature::{RandomizedSigner, SignatureEncoding, Signer, hazmat::PrehashVerifier};
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, PrivateKey, pkcs1v15, pss};
use sha2::{Digest, Sha256, Sha384, Sha512};

/// The same numbers in every run.
struct Numbers(u64);
impl TryRng for Numbers {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(self.try_next_u64()? as u32)
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        self.0 += 1;
        let hash = Sha256::digest(self.0.to_le_bytes());
        Ok(u64::from_le_bytes(hash[..8].try_into().unwrap()))
    }
    fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), Infallible> {
        for chunk in out.chunks_mut(8) {
            chunk.copy_from_slice(&self.try_next_u64()?.to_le_bytes()[..chunk.len()]);
        }
        Ok(())
    }
}
impl TryCryptoRng for Numbers {}

struct Key {
    private: PrivateKey,
    der: Vec<u8>,
}
impl Key {
    fn new(bits: usize) -> Key {
        let private = PrivateKey::new(&mut Numbers(bits as u64), bits).unwrap();
        let der = private.to_public_key().to_pkcs1_der().unwrap().as_bytes().to_vec();
        Key { private, der }
    }
    fn len(&self) -> usize {
        self.private.n().bit_width().div_ceil(8) as usize
    }
    fn sign_pkcs1(&self, message: &[u8]) -> Vec<u8> {
        pkcs1v15::SigningKey::<Sha256>::new(self.private.clone()).sign(message).to_vec()
    }
    fn sign_pss(&self, message: &[u8]) -> Vec<u8> {
        pss::SigningKey::<Sha256>::new(self.private.clone()).sign_with_rng(&mut Numbers(7), message).to_vec()
    }
    /// The block inside a signature.
    fn block(&self, signature: &[u8]) -> Vec<u8> {
        let number = BoxedUint::from_be_slice(signature, self.private.n().bits_precision()).unwrap();
        let bytes = rsa::hazmat::rsa_encrypt(&self.private, &number).unwrap().to_be_bytes();
        bytes[bytes.len() - self.len()..].to_vec()
    }
    /// `block ^ d mod n`: a signature of any block, also of a wrong one.
    fn sign_block(&self, block: &[u8]) -> Vec<u8> {
        let number = BoxedUint::from_be_slice(block, self.private.n().bits_precision()).unwrap();
        let result = rsa::hazmat::rsa_decrypt(None::<&mut Numbers>, &self.private, &number).unwrap();
        let bytes = result.to_be_bytes();
        bytes[bytes.len() - self.len()..].to_vec()
    }
}
macro_rules! both {
    ($key:expr, $message:expr, $signature:expr, $hash:ty) => {{
        let (key, message, signature): (&[u8], &[u8], &[u8]) = ($key, $message, $signature);
        let public = rsa::PublicKey::from_pkcs1_der(key).unwrap();
        let hash = <$hash>::digest(message);
        let pkcs1 = pkcs1v15::Signature::try_from(signature)
            .is_ok_and(|s| pkcs1v15::VerifyingKey::<$hash>::new(public.clone()).verify_prehash(&hash, &s).is_ok());
        let pss = pss::Signature::try_from(signature)
            .is_ok_and(|s| pss::VerifyingKey::<$hash>::new(public).verify_prehash(&hash, &s).is_ok());
        let ours = (verify_pkcs1::<$hash>(key, message, signature), verify_pss::<$hash>(key, message, signature));
        assert_eq!(ours, (pkcs1, pss), "differs from the rsa crate");
        ours
    }};
}

const MESSAGE: &[u8] = b"what the server signed";

#[test]
fn accepts_good_signatures_of_all_sizes_and_hashes() {
    // Also sizes where the block is one byte shorter than the key, and where the first byte is not full.
    for bits in [2048, 2049, 2050, 2056, 3072, 3073, 4096] {
        let key = Key::new(bits);
        assert_eq!(key.private.n().bit_width(), bits as u32);
        macro_rules! check {
            ($hash:ty) => {
                let pkcs1 = pkcs1v15::SigningKey::<$hash>::new(key.private.clone()).sign(MESSAGE).to_vec();
                let pss =
                    pss::SigningKey::<$hash>::new(key.private.clone()).sign_with_rng(&mut Numbers(3), MESSAGE).to_vec();
                assert_eq!(both!(&key.der, MESSAGE, &pkcs1, $hash), (true, false), "{bits}");
                assert_eq!(both!(&key.der, MESSAGE, &pss, $hash), (false, true), "{bits}");
                assert_eq!(both!(&key.der, b"other", &pkcs1, $hash), (false, false));
                assert_eq!(both!(&key.der, b"other", &pss, $hash), (false, false));
            };
        }
        check!(Sha256);
        check!(Sha384);
        check!(Sha512);
        let signature = key.sign_pkcs1(MESSAGE);
        assert_eq!(both!(&key.der, MESSAGE, &signature, Sha384), (false, false), "the wrong hash");
        assert_eq!(both!(&Key::new(2048 + bits % 2).der, MESSAGE, &signature, Sha256).1, false);
    }
}

#[test]
fn refuses_every_changed_byte_of_the_block() {
    let key = Key::new(2048);
    for (signature, good) in [(key.sign_pkcs1(MESSAGE), (true, false)), (key.sign_pss(MESSAGE), (false, true))] {
        let block = key.block(&signature);
        assert_eq!(key.sign_block(&block), signature);
        assert_eq!(both!(&key.der, MESSAGE, &signature, Sha256), good);
        for at in 0..block.len() {
            let mut bad = block.clone();
            bad[at] ^= 1 << (at % 7);
            // The first byte may lift the block above the modulus, which cannot be signed.
            if at > 0 {
                assert_eq!(both!(&key.der, MESSAGE, &key.sign_block(&bad), Sha256), (false, false), "byte {at}");
            }
            let mut bad = signature.clone();
            bad[at] ^= 1 << (at % 8);
            assert_eq!(both!(&key.der, MESSAGE, &bad, Sha256), (false, false), "signature byte {at}");
        }
    }
}

#[test]
fn refuses_forged_padding() {
    let key = Key::new(2048);
    let block = key.block(&key.sign_pkcs1(MESSAGE));
    let info = block[block.len() - 51..].to_vec();
    let refuse = |what: &str, block: Vec<u8>| {
        assert_eq!(block.len(), 256, "{what}");
        assert_eq!(both!(&key.der, MESSAGE, &key.sign_block(&block), Sha256), (false, false), "{what}");
    };
    let build = |kind: u8, filler: usize, info: &[u8], garbage: usize| {
        let mut block = vec![0, kind];
        block.extend(vec![0xff; filler]);
        block.push(0);
        block.extend(info);
        block.extend(vec![0xff; garbage]);
        block
    };
    assert_eq!(build(1, 202, &info, 0), block);
    refuse("encryption padding", build(2, 202, &info, 0));
    refuse("no padding type", build(0, 202, &info, 0));
    // The classic forgery against checks that parse the block from the front.
    refuse("short padding and garbage behind the hash", build(1, 8, &info, 194));
    // The same content without the NULL parameters. ESP-IDF and rustls refuse it too.
    let mut no_null = info.clone();
    no_null.drain(15..17);
    no_null[1] -= 2;
    no_null[3] -= 2;
    refuse("no parameters", build(1, 204, &no_null, 0));
    refuse("only the hash", build(1, 221, &info[19..], 0));
    refuse("all zero", vec![0; 256]);
}

#[test]
fn refuses_other_salt_lengths() {
    let key = Key::new(2048);
    for salt in [0, 20, 31, 33, 64] {
        let signer = pss::SigningKey::<Sha256>::new_with_salt_len(key.private.clone(), salt);
        let signature = signer.sign_with_rng(&mut Numbers(9), MESSAGE).to_vec();
        assert!(!verify_pss::<Sha256>(&key.der, MESSAGE, &signature), "salt of {salt} bytes");
    }
}

#[test]
fn refuses_numbers_and_lengths_that_do_not_fit() {
    let key = Key::new(2048);
    let modulus = key.private.n().to_be_bytes().to_vec();
    for (signature, good) in [(key.sign_pkcs1(MESSAGE), (true, false)), (key.sign_pss(MESSAGE), (false, true))] {
        let check =
            |s: &[u8]| (verify_pkcs1::<Sha256>(&key.der, MESSAGE, s), verify_pss::<Sha256>(&key.der, MESSAGE, s));
        assert_eq!(check(&signature), good);
        // The same number again, one modulus higher. It fits in 256 bytes for some signatures only.
        let mut sum = vec![0; 257];
        let mut carry = 0;
        for i in (0..256).rev() {
            let value = signature[i] as u32 + modulus[i] as u32 + carry;
            sum[i + 1] = value as u8;
            carry = value >> 8;
        }
        sum[0] = carry as u8;
        assert_eq!(check(&sum), (false, false));
        if carry == 0 {
            assert_eq!(check(&sum[1..]), (false, false));
        }
        let longer = [&[0], &signature[..]].concat();
        for bad in [&signature[..255], &signature[1..], &longer, &[], &modulus, &[0; 256], &[0xff; 256], &[0; 5000]] {
            assert_eq!(check(bad), (false, false));
        }
        let mut one = [0; 256];
        one[255] = 1;
        assert_eq!(check(&one), (false, false));
        let mut below = modulus.clone();
        below[255] -= 1;
        assert_eq!(check(&below), (false, false));
    }
}

#[test]
fn signature_plus_modulus_that_fits() {
    // A signature below 2^2048 - n, so that adding the modulus keeps 256 bytes. This must fail because of its
    // value, not its length: without that check it would be accepted.
    let key = Key::new(2048);
    let modulus = key.private.n();
    for number in 0..200u8 {
        let message = [number];
        let signature = key.sign_pkcs1(&message);
        let value = BoxedUint::from_be_slice(&signature, 2048).unwrap();
        let sum = value.wrapping_add(modulus.as_ref());
        if sum < value {
            continue;
        }
        assert!(verify_pkcs1::<Sha256>(&key.der, &message, &signature));
        assert!(!verify_pkcs1::<Sha256>(&key.der, &message, &sum.to_be_bytes()));
        return;
    }
    panic!("no small signature found");
}

/// A key with any numbers, as DER.
fn der_key(modulus: &[u8], exponent: &[u8]) -> Vec<u8> {
    let integer = |bytes: &[u8]| {
        let mut body = if bytes.first().is_some_and(|b| *b >= 0x80) { vec![0] } else { vec![] };
        body.extend(bytes);
        [vec![2, 0x82, (body.len() >> 8) as u8, body.len() as u8], body].concat()
    };
    // Short lengths need the short form.
    let small = [vec![2, exponent.len() as u8], exponent.to_vec()].concat();
    let body = [integer(modulus), small].concat();
    [vec![0x30, 0x82, (body.len() >> 8) as u8, body.len() as u8], body].concat()
}

#[test]
fn refuses_bad_keys() {
    let key = Key::new(2048);
    let modulus = key.private.n().to_be_bytes().to_vec();
    let signature = key.sign_pkcs1(MESSAGE);
    let check = |der: &[u8], signature: &[u8]| {
        verify_pkcs1::<Sha256>(der, MESSAGE, signature) || verify_pss::<Sha256>(der, MESSAGE, signature)
    };
    assert_eq!(der_key(&modulus, &[1, 0, 1]), key.der);
    assert!(check(&key.der, &signature));
    // With exponent 1 the block is its own signature.
    let block = key.block(&signature);
    for exponent in [&[1][..], &[2], &[0], &[1, 0, 0], &[1, 0, 0, 0, 1]] {
        assert!(!check(&der_key(&modulus, exponent), &block));
        assert!(!check(&der_key(&modulus, exponent), &signature));
    }
    let mut even = modulus.clone();
    even[255] &= 0xfe;
    assert!(!check(&der_key(&even, &[1, 0, 1]), &signature));
    for der in [&key.der[..key.der.len() - 1], &[], &[0x30, 0], &[key.der.as_slice(), &[0]].concat()] {
        assert!(!check(der, &signature));
    }
    // Too short and too long.
    let weak = Key::new(1024);
    assert!(!verify_pkcs1::<Sha256>(&weak.der, MESSAGE, &weak.sign_pkcs1(MESSAGE)));
    let mut long = vec![0xff; 513];
    assert!(!check(&der_key(&long, &[1, 0, 1]), &[1; 513]));
    long.resize(512, 0xff);
    assert!(!check(&der_key(&long, &[1, 0, 1]), &[1; 512]));
}

/// The key of every RSA root that the remote trusts has a size and exponent that we support.
#[test]
fn supports_all_public_roots() {
    let mut found = 0;
    for root in webpki_roots::TLS_SERVER_ROOTS {
        let info = root.subject_public_key_info.as_ref();
        // OID of rsaEncryption, NULL, then the key as a bit string.
        let id = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1, 5, 0];
        let Some(at) = info.windows(id.len()).position(|w| w == id) else { continue };
        let bits = &info[at + id.len()..];
        assert_eq!((bits[0], bits[1], bits[4]), (3, 0x82, 0));
        let key = <pkcs1::RsaPublicKey<pkcs1::UintRef>>::try_from(&bits[5..]).unwrap();
        let (len, exponent) = (key.modulus.as_bytes().len(), key.public_exponent.as_bytes());
        // Not all of them are 3 or 65537: one is 43147.
        let good_exponent = exponent.len() <= 4 && exponent.last().is_some_and(|b| b % 2 == 1);
        assert!((256..=512).contains(&len) && good_exponent, "{len} {exponent:?}");
        found += 1;
    }
    assert!(found > 50, "{found}");
}
