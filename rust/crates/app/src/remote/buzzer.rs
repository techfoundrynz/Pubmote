c_enum! { pub enum BuzzerPattern { None = 0, Melody = 1, Solid = 2, } }
/// Frequency 0 is silence. A short gap comes off the end of each step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BuzzerNote { pub frequency: u16, pub duration_ms: u16 }
pub fn buzzer_init() { todo!() }
pub fn buzzer_deinit() { todo!() }
pub fn buzzer_play_sequence(_notes: &'static [BuzzerNote], _repeat: bool) { todo!() }
pub fn buzzer_sequence_playing() -> bool { todo!() }
pub fn buzzer_set_pattern(_pattern: BuzzerPattern) { todo!() }
/// `duration` in ms; see the C code for 0 and negative values.
pub fn buzzer_set_tone(_frequency: u16, _duration: i32) { todo!() }
pub fn buzzer_stop() { todo!() }
