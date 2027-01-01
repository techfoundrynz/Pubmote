//! What the buzzer plays and when, without the PWM.
use crate::tones::*;

/// Full scale of the 10 bit PWM timer.
pub const MAX_DUTY: u32 = (1 << 10) - 1;
const ON_DUTY: u32 = MAX_DUTY / 2;
const TICK_MS: i32 = 50;
/// Faster than the idle tick, so short notes keep their timing.
const SEQUENCE_TICK_MS: i32 = 10;
const NOTE_GAP_MS: i32 = 18;
const MELODY: [(u16, i32); 8] = [
    (NOTE_C4, 100),
    (NOTE_D4, 100),
    (NOTE_E4, 100),
    (NOTE_F4, 100),
    (NOTE_G4, 100),
    (NOTE_A4, 100),
    (NOTE_B4, 100),
    (NOTE_C5, 200),
];
const MELODY_MS: i32 = 900;
/// The limit for Lua games.
pub const MAX_NOTES: usize = 128;

c_enum! { pub enum BuzzerPattern { None = 0, Melody = 1, Solid = 2, } }

/// Frequency 0 is silence. A short gap comes off the end of each step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BuzzerNote {
    pub frequency: u16,
    pub duration_ms: u16,
}
/// The PWM channel of the buzzer.
pub trait Tone {
    fn set_frequency(&mut self, hz: u32);
    fn set_duty(&mut self, duty: u32);
}

struct Sequence {
    index: usize,
    repeat: bool,
    tone_left: i32,
    gap_left: i32,
}
pub struct Buzzer<T> {
    out: T,
    /// The duty that means silence: the pin is then at its inactive level.
    off_duty: u32,
    duty: u32,
    pattern: BuzzerPattern,
    frequency: u32,
    time_left: i32,
    sequence: Option<Sequence>,
    notes: [BuzzerNote; MAX_NOTES],
    note_count: usize,
    // Patterns and sequences share one timer, but each remembers only the frequency that it set itself. So a
    // tone can be played with the frequency that the other kind left in the timer.
    last_pattern_hz: u32,
    last_sequence_hz: u32,
}
impl<T: Tone> Buzzer<T> {
    pub const fn new(out: T, active_high: bool) -> Self {
        Buzzer {
            out,
            off_duty: if active_high { 0 } else { MAX_DUTY },
            duty: 0,
            pattern: BuzzerPattern::None,
            frequency: 0,
            time_left: 0,
            sequence: None,
            notes: [BuzzerNote { frequency: 0, duration_ms: 0 }; MAX_NOTES],
            note_count: 0,
            last_pattern_hz: 0,
            last_sequence_hz: 0,
        }
    }
    pub fn off_duty(&self) -> u32 {
        self.off_duty
    }
    pub fn is_sequence_playing(&self) -> bool {
        self.sequence.is_some()
    }
    /// A tone, melody or sequence has not ended yet.
    pub fn is_busy(&self) -> bool {
        self.pattern != BuzzerPattern::None || self.sequence.is_some()
    }
    /// The next tone and the next sequence set the timer, whatever the other kind has left there.
    pub fn forget_frequency(&mut self) {
        (self.last_pattern_hz, self.last_sequence_hz) = (0, 0);
    }
    fn set_duty(&mut self, duty: u32) {
        if self.duty != duty {
            self.out.set_duty(duty);
            self.duty = duty;
        }
    }
    pub fn stop(&mut self) {
        self.pattern = BuzzerPattern::None;
        self.sequence = None;
        self.set_duty(self.off_duty);
    }
    /// Silences the pin but leaves the pattern and sequence running, for rests.
    fn set_tone_output(&mut self, hz: u32) {
        if hz > 0 && hz != self.last_sequence_hz {
            self.out.set_frequency(hz);
            self.last_sequence_hz = hz;
        }
        self.set_duty(if hz > 0 { ON_DUTY } else { self.off_duty });
    }
    fn begin_note(&mut self) {
        let Some(s) = &mut self.sequence else { return };
        let note = self.notes[s.index];
        let total = note.duration_ms as i32;
        s.gap_left = if total > NOTE_GAP_MS * 2 { NOTE_GAP_MS } else { 0 };
        s.tone_left = total - s.gap_left;
        self.set_tone_output(note.frequency as u32);
    }
    fn sequence_step(&mut self, elapsed_ms: i32) {
        let Some(s) = &mut self.sequence else { return };
        let mut tone_ended = false;
        if s.tone_left > 0 {
            s.tone_left -= elapsed_ms;
            if s.tone_left > 0 {
                return;
            }
            tone_ended = true;
        }
        let mut in_gap = false;
        if s.gap_left > 0 {
            s.gap_left -= elapsed_ms;
            in_gap = s.gap_left > 0;
        }
        let mut finished = false;
        if !in_gap {
            s.index += 1;
            if s.index >= self.note_count {
                finished = !s.repeat;
                s.index = 0;
            }
        }
        if tone_ended {
            self.set_tone_output(NOTE_REST as u32);
        }
        if finished {
            self.stop();
        } else if !in_gap {
            self.begin_note();
        }
    }
    /// Notes after the first [`MAX_NOTES`] are left out.
    pub fn play_sequence(&mut self, notes: &[BuzzerNote], repeat: bool) {
        self.stop();
        if notes.is_empty() {
            return;
        }
        self.note_count = notes.len().min(MAX_NOTES);
        self.notes[..self.note_count].copy_from_slice(&notes[..self.note_count]);
        self.sequence = Some(Sequence { index: 0, repeat, tone_left: 0, gap_left: 0 });
        self.begin_note();
    }
    pub fn set_pattern(&mut self, pattern: BuzzerPattern) {
        match pattern {
            BuzzerPattern::Melody => {
                self.pattern = pattern;
                self.time_left = MELODY_MS;
            }
            BuzzerPattern::Solid => {
                self.pattern = pattern;
                self.frequency = NOTE_C5 as u32;
                if self.time_left <= 0 {
                    self.time_left = 200;
                }
            }
            BuzzerPattern::None => {
                self.stop();
                self.frequency = 0;
                self.time_left = 0;
            }
        }
    }
    /// A tone for `duration_ms`. A negative time plays one tick. The first tick starts it.
    pub fn set_tone(&mut self, hz: u16, duration_ms: i32) {
        self.stop();
        self.pattern = BuzzerPattern::Solid;
        self.frequency = hz as u32;
        self.time_left = duration_ms;
    }
    fn melody_frequency(&self) -> u32 {
        let elapsed = MELODY_MS - self.time_left;
        let mut start = 0;
        for (hz, ms) in MELODY {
            if (start..start + ms).contains(&elapsed) {
                return hz as u32;
            }
            start += ms;
        }
        MELODY[0].0 as u32
    }
    /// One round of `buzzer_task`. Returns the time to the next one in ms.
    pub fn tick(&mut self) -> u32 {
        if self.sequence.is_some() {
            self.sequence_step(SEQUENCE_TICK_MS);
            return SEQUENCE_TICK_MS as u32;
        }
        if self.time_left == 0 || self.pattern == BuzzerPattern::None {
            self.time_left = 0;
            self.stop();
            return TICK_MS as u32;
        }
        if self.pattern == BuzzerPattern::Melody {
            self.frequency = self.melody_frequency();
        }
        if self.frequency != self.last_pattern_hz {
            self.out.set_frequency(self.frequency);
            self.last_pattern_hz = self.frequency;
        }
        self.set_duty(ON_DUTY);
        self.time_left = (self.time_left - TICK_MS).max(0);
        TICK_MS as u32
    }
}
