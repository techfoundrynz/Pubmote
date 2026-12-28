//! RSA signature checks (RFC 8017) on integers of a fixed size on the stack.
//!
//! Not from the `rsa` crate: it keeps the prepared key behind an `Arc` on the heap, and reference counts do
//! not work in PSRAM on the ESP32-S3. The tests compare both. Everything here is public data, so the time it
//! takes gives nothing away.
use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U2048, U3072, U4096, Uint};
use pkcs1::RsaPublicKey;
use sha2::{Digest, Sha256, Sha384, Sha512};

const MAX_BYTES: usize = U4096::BYTES;

/// A hash with the start of the `DigestInfo` that PKCS #1 v1.5 puts in front of its value.
pub trait Hash: Digest {
    const PREFIX: [u8; 19];
}
/// The three prefixes differ in the number of the hash and in two lengths.
const fn prefix(id: u8, len: u8) -> [u8; 19] {
    [0x30, 17 + len, 0x30, 0x0d, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, id, 5, 0, 4, len]
}
impl Hash for Sha256 {
    const PREFIX: [u8; 19] = prefix(1, 32);
}
impl Hash for Sha384 {
    const PREFIX: [u8; 19] = prefix(2, 48);
}
impl Hash for Sha512 {
    const PREFIX: [u8; 19] = prefix(3, 64);
}

/// The message block that a signature was made from.
struct Encoded {
    /// Big endian. The last `key_len` bytes count.
    bytes: [u8; MAX_BYTES],
    key_bits: usize,
}
impl Encoded {
    fn key_len(&self) -> usize {
        self.key_bits.div_ceil(8)
    }
    /// The last `len` bytes, if everything in front of them is zero.
    fn tail(&self, len: usize) -> Option<&[u8]> {
        let (front, tail) = self.bytes.split_at(MAX_BYTES - len);
        front.iter().all(|byte| *byte == 0).then_some(tail)
    }
}

/// `signature ^ e mod n` (RSAVP1). `None` for a bad key and for a signature that is no number below the modulus
/// with the length of the key. Keys have 2048 to 4096 bits: less is not secure, and no public root has more.
fn open(key: &[u8], signature: &[u8]) -> Option<Encoded> {
    let key = <RsaPublicKey<pkcs1::UintRef>>::try_from(key).ok()?;
    let modulus = key.modulus.as_bytes();
    let key_bits = modulus.len() * 8 - modulus.first()?.leading_zeros() as usize;
    let exponent = key.public_exponent.as_bytes();
    if !(2048..=MAX_BYTES * 8).contains(&key_bits) || signature.len() != modulus.len() || exponent.len() > 4 {
        return None;
    }
    let exponent = exponent.iter().fold(0, |e, byte| e << 8 | *byte as u32);
    // Even exponents do not exist, and 1 would make every signature its own message.
    if exponent < 3 || exponent % 2 == 0 {
        return None;
    }
    let mut encoded = Encoded { bytes: [0; MAX_BYTES], key_bits };
    let out = &mut encoded.bytes;
    match key_bits {
        ..=2048 => power::<{ U2048::LIMBS }>(modulus, signature, exponent, out)?,
        2049..=3072 => power::<{ U3072::LIMBS }>(modulus, signature, exponent, out)?,
        _ => power::<{ U4096::LIMBS }>(modulus, signature, exponent, out)?,
    }
    Some(encoded)
}

/// Kept out of line, so that only the size in use takes stack.
#[inline(never)]
fn power<const LIMBS: usize>(modulus: &[u8], base: &[u8], exponent: u32, out: &mut [u8; MAX_BYTES]) -> Option<()> {
    let modulus = number::<LIMBS>(modulus);
    let base = number::<LIMBS>(base);
    if base >= modulus {
        return None;
    }
    let params = FixedMontyParams::new_vartime(Option::from(Odd::new(modulus))?);
    let base = FixedMontyForm::new(&base, &params);
    let mut result = base;
    for bit in (0..exponent.ilog2()).rev() {
        result = result.square();
        if exponent >> bit & 1 != 0 {
            result = result.mul(&base);
        }
    }
    let words = result.retrieve().to_words();
    for (chunk, word) in out.rchunks_exact_mut(size_of::<crypto_bigint::Word>()).zip(words) {
        chunk.copy_from_slice(&word.to_be_bytes());
    }
    Some(())
}
fn number<const LIMBS: usize>(bytes: &[u8]) -> Uint<LIMBS> {
    let mut words = [0; LIMBS];
    for (word, chunk) in words.iter_mut().zip(bytes.rchunks(size_of::<crypto_bigint::Word>())) {
        *word = chunk.iter().fold(0, |w, byte| w << 8 | *byte as crypto_bigint::Word);
    }
    Uint::from_words(words)
}

/// RSASSA-PKCS1-v1_5. Compares the whole block with the only correct one, so there is no parser to fool.
pub fn verify_pkcs1<H: Hash>(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let check = || {
        let encoded = open(key, signature)?;
        let block = encoded.tail(encoded.key_len())?;
        let hash = H::digest(message);
        let (padding, info) = block.split_at(block.len() - H::PREFIX.len() - hash.len());
        let (prefix, value) = info.split_at(H::PREFIX.len());
        let (start, padding) = padding.split_at(2);
        let (end, filler) = padding.split_last()?;
        let good = start == [0, 1] && filler.iter().all(|b| *b == 0xff) && *end == 0;
        (good && prefix == H::PREFIX && value == &hash[..]).then_some(())
    };
    check().is_some()
}

/// RSASSA-PSS with MGF1 of the same hash. TLS and the web PKI require a salt as long as the hash.
pub fn verify_pss<H: Hash>(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let check = || {
        let encoded = open(key, signature)?;
        let hash_len = <H as Digest>::output_size();
        // The block has one bit less than the key, so with some sizes one byte less.
        let bits = encoded.key_bits - 1;
        let block = encoded.tail(bits.div_ceil(8))?;
        let (&trailer, block) = block.split_last()?;
        let (masked, hash) = block.split_at(block.len() - hash_len);
        // Bits of the first byte that are not part of the block.
        let first = 0xffu8 >> ((8 - bits % 8) % 8);
        if trailer != 0xbc || masked.first()? & !first != 0 {
            return None;
        }
        // Unmask the data part.
        let mut data = [0; MAX_BYTES];
        let data = &mut data[..masked.len()];
        for (counter, (out, masked)) in data.chunks_mut(hash_len).zip(masked.chunks(hash_len)).enumerate() {
            let mask = H::new().chain_update(hash).chain_update((counter as u32).to_be_bytes()).finalize();
            out.iter_mut().zip(masked).zip(mask).for_each(|((out, a), b)| *out = a ^ b);
        }
        data[0] &= first;
        let (padding, salt) = data.split_at(data.len() - hash_len);
        let (one, zeros) = padding.split_last()?;
        if *one != 1 || zeros.iter().any(|byte| *byte != 0) {
            return None;
        }
        let expected = H::new().chain_update([0; 8]).chain_update(H::digest(message)).chain_update(salt).finalize();
        (expected[..] == *hash).then_some(())
    };
    check().is_some()
}
