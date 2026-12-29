use crate::EspResult;
use std::sync::Mutex;

/// What `arm` was called with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Armed {
    pub gpio: i32,
    pub program: std::vec::Vec<u32>,
    pub period_us: u32,
}
struct Ulp {
    memory: [u32; 128],
    started: bool,
    armed: Option<Armed>,
}
static ULP: Mutex<Ulp> = Mutex::new(Ulp { memory: [0; 128], started: false, armed: None });

/// Stops the coprocessor and forgets the program for the next wake.
pub fn disarm() {
    let mut ulp = ULP.lock().unwrap();
    ulp.started = false;
    ulp.armed = None;
}
/// Loads a program that the wake stub starts when `gpio` wakes the chip, and
/// then every `period_us`. `memory` sets data words. The pad pulls must be set.
pub fn arm(gpio: i32, program: &[u32], period_us: u32, memory: &[(usize, u32)]) -> EspResult {
    let mut ulp = ULP.lock().unwrap();
    ulp.memory[..program.len()].copy_from_slice(program);
    for (word, value) in memory {
        ulp.memory[*word] = *value;
    }
    ulp.armed = Some(Armed { gpio, program: program.to_vec(), period_us });
    Ok(())
}
/// True when the wake stub of this boot started the program.
pub fn started() -> bool {
    ULP.lock().unwrap().started
}
/// Stops the timer, waits for a running pass and stops the clock.
pub fn stop() {
    super::time::delay_us(100);
}
/// Reads a data word. The ULP only writes the low 16 bits.
pub fn read(word: usize) -> u32 {
    ULP.lock().unwrap().memory[word]
}
pub fn write(word: usize, value: u32) {
    ULP.lock().unwrap().memory[word] = value;
}
pub mod fake {
    pub use super::Armed;
    use super::*;
    pub fn reset() {
        disarm();
        ULP.lock().unwrap().memory = [0; 128];
    }
    pub fn armed() -> Option<Armed> {
        ULP.lock().unwrap().armed.clone()
    }
    /// As if the wake stub started the program, with these data words.
    pub fn start(memory: &[(usize, u32)]) {
        ULP.lock().unwrap().started = true;
        for (word, value) in memory {
            write(*word, *value);
        }
    }
}
