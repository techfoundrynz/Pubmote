//! Random numbers for TLS, from the operating system.
pub fn fill(buf: &mut [u8]) {
    getrandom::fill(buf).expect("the operating system has random numbers");
}
