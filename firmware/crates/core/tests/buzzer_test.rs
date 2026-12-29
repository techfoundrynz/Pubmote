mod common;
use common::*;
use pm_core::{buzzer::*, tones::NOTE_C5};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Log {
    lines: Vec<String>,
    count: u32,
    hash: Fnv,
}
impl Log {
    fn out(&mut self, kind: char, value: i32) {
        self.count += 1;
        if self.count <= 600 {
            self.lines.push(format!("{kind} {value}"));
        }
        self.hash.add(kind as u32);
        self.hash.add(value as u32);
    }
}
#[derive(Clone, Default)]
struct Out(Rc<RefCell<Log>>);
impl Tone for Out {
    fn set_frequency(&mut self, hz: u32) {
        self.0.borrow_mut().out('f', hz as i32);
    }
    fn set_duty(&mut self, duty: u32) {
        self.0.borrow_mut().out('d', duty as i32);
    }
}
/// The random commands of the recording.
fn play(active_high: bool) -> Out {
    let out = Out::default();
    let log = |kind, value| out.0.borrow_mut().out(kind, value);
    let mut buzzer = Buzzer::new(out.clone(), active_high);
    log('c', buzzer.off_duty() as i32);
    let mut random = Lcg(1);
    for tick in 1..=40000 {
        log('t', buzzer.tick() as i32);
        if tick == 40000 {
            break;
        }
        let k = random.next();
        if k % 19 != 0 {
            continue;
        }
        let arg = random.next();
        match (k >> 8) % 9 {
            0 => buzzer.stop(),
            1 => buzzer.set_pattern(BuzzerPattern::from_raw((arg % 3) as i32).unwrap()),
            2 => {
                let hz = if arg % 5 != 0 { 80 + arg % 3000 } else { 0 };
                let ms = ((arg >> 16) % 700) as i32 - 50;
                // `buzzer_set_tone` in `pm-services` makes this check.
                if hz == 0 || ms == 0 {
                    buzzer.set_pattern(BuzzerPattern::None);
                } else {
                    buzzer.set_tone(hz as u16, ms);
                }
            }
            3 => buzzer.set_tone(NOTE_C5, 500),
            4 => match arg % 3 {
                1 => buzzer.set_tone(NOTE_C5, 500),
                2 => buzzer.set_pattern(BuzzerPattern::Melody),
                _ => {}
            },
            _ => {
                buzzer.stop();
                let notes: Vec<_> = (0..arg % 17)
                    .map(|_| {
                        let v = random.next();
                        let frequency = if v % 4 != 0 { 80 + v % 5 * 100 } else { 0 } as u16;
                        BuzzerNote { frequency, duration_ms: 1 + ((v >> 8) % 120) as u16 }
                    })
                    .collect();
                buzzer.play_sequence(&notes, arg >> 8 & 1 == 1);
            }
        }
        log('p', buzzer.is_sequence_playing() as i32);
    }
    out
}
#[test]
fn pwm_calls_match_the_recording() {
    for (level, active_high) in [(1, true), (0, false)] {
        let text = golden(&format!("buzzer_{level}.txt"));
        let (expected, end) = text.trim_end().rsplit_once('\n').unwrap();
        let out = play(active_high);
        let log = out.0.borrow();
        for (i, (got, want)) in log.lines.iter().zip(expected.lines()).enumerate() {
            assert_eq!(got, want, "line {}, active high: {active_high}", i + 1);
        }
        assert_eq!(format!("hash {} {:016x}", log.count, log.hash.0), end);
    }
}
#[test]
fn a_long_sequence_is_cut() {
    let mut buzzer = Buzzer::new(Out::default(), true);
    buzzer.play_sequence(&[BuzzerNote { frequency: 440, duration_ms: 10 }; 200], false);
    let ticks = (0..1000).take_while(|_| buzzer.is_sequence_playing() && buzzer.tick() == 10).count();
    assert_eq!(ticks, MAX_NOTES);
}
