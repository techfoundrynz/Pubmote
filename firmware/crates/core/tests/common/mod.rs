//! Reads the files in `tests/golden/input`, which were recorded from the C++ firmware 0.12.1.
#![allow(dead_code)]
use std::{fs, path::PathBuf};

pub fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/input").join(name)
}
pub fn golden(name: &str) -> String {
    let path = path(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
/// The fields of all lines that start with `kind`, without it.
pub fn records<'a>(text: &'a str, kind: &'a str) -> impl Iterator<Item = Vec<&'a str>> {
    let split = text.lines().map(|line| line.split(' '));
    split.filter_map(move |mut fields| (fields.next() == Some(kind)).then(|| fields.collect()))
}
pub fn hex32(s: &str) -> u32 {
    u32::from_str_radix(s, 16).unwrap()
}
pub fn hex64(s: &str) -> u64 {
    u64::from_str_radix(s, 16).unwrap()
}
/// FNV-1a over 32-bit words.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fnv(pub u64);
impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf29ce484222325)
    }
}
impl Fnv {
    pub fn add(&mut self, v: u32) {
        self.0 = (self.0 ^ v as u64).wrapping_mul(0x100000001b3);
    }
    pub fn add_f32(&mut self, f: f32) {
        self.add(bits_of(f));
    }
    pub fn add_line(&mut self, s: &str) {
        s.bytes().chain(std::iter::once(b'\n')).for_each(|b| self.add(b as u32));
    }
}
/// One bit pattern for every NaN.
pub fn bits_of(f: f32) -> u32 {
    if f.is_nan() { 0x7fc00000 } else { f.to_bits() }
}
/// The random numbers of the recordings.
pub struct Lcg(pub u32);
impl Lcg {
    pub fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0 ^ (self.0 >> 16)
    }
}
