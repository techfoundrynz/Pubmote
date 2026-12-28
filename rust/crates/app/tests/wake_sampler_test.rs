//! Ports of `tests/wake_hold_test.cpp` and `tests/wake_rtc_restore_test.cpp`,
//! and of the wake stub around them. The ULP program is checked twice: its words
//! are the ones of ESP-IDF's macro assembler, and a simulator runs those words.
use pm_app::remote::wake_button_sampler::{WakeButtonSample::*, *};
use pm_hal::{EspErr, fake, task::Wdt, ulp, ulp_fsm, wake_sampler::*};
use std::{cell::RefCell, collections::BTreeMap};

const RESULT: usize = 126;
const COUNT: usize = 127;

#[test]
fn program_is_what_the_idf_assembler_makes() {
    let golden = include_str!("../../../tests/golden/wake_ulp_program.txt");
    let mut programs = 0;
    for line in golden.lines() {
        let mut fields = line.split_whitespace();
        let mut number = || fields.next().unwrap().parse::<u32>().unwrap();
        let program = wake_button_program(number(), number());
        let words: Vec<u32> = fields.map(|w| u32::from_str_radix(w, 16).unwrap()).collect();
        assert_eq!(program.to_vec(), words, "{line}");
        programs += 1;
    }
    assert_eq!(programs, 44); // 22 pads, 2 levels.
}

#[derive(Debug)]
struct Outcome {
    result: u32,
    samples: u32,
    ticks: u32,
}
/// Runs the machine words of the program once per timer tick.
fn run(gpio: u32, active_level: u32, release_tick: u32, repress_tick: u32) -> Outcome {
    let program = wake_button_program(gpio, active_level);
    let mut memory = [0u32; 128];
    memory[..program.len()].copy_from_slice(&program);
    memory[RESULT] = Pending as u32;
    let (mut timer, mut ticks) = (true, 0);
    while timer && ticks < 100 {
        ticks += 1;
        // FSM registers need not survive HALT; only RTC memory is retained.
        let mut reg = [0xffffu16; 4];
        let held = ticks < release_tick || ticks >= repress_tick;
        let (mut pc, mut steps, mut halted) = (0usize, 0, false);
        while !halted {
            steps += 1;
            assert!(steps < 100 && pc < program.len());
            let word = memory[pc];
            pc += 1;
            let bits = |low: u32, count: u32| word >> low & ((1 << count) - 1);
            let (d, s) = (bits(0, 2) as usize, bits(2, 2) as usize);
            match bits(28, 4) {
                // RD_REG: RTC_IO, RTC_GPIO_IN_REG, one bit into R0.
                2 => {
                    assert_eq!(bits(0, 10), 1 << 8 | (ulp_fsm::RTC_GPIO_IN_REG & 0x3FF) >> 2);
                    assert!(bits(18, 5) == gpio + 10 && bits(23, 5) == gpio + 10);
                    reg[0] = if held { active_level } else { 1 - active_level } as u16;
                }
                // WR_REG: only the stop of the ULP timer.
                1 => {
                    assert_eq!(word, ulp_fsm::end());
                    timer = false;
                }
                7 => {
                    assert_eq!(bits(26, 2), 1, "only immediate operands");
                    let value = bits(4, 16) as u16;
                    reg[d] = match bits(21, 4) {
                        0 => reg[s].wrapping_add(value),
                        1 => reg[s].wrapping_sub(value),
                        4 => value,
                        other => panic!("ALU operation {other}"),
                    };
                }
                8 => match bits(26, 2) {
                    0 => {
                        assert_eq!(bits(16, 2), 0, "only lower than");
                        if (reg[0] as u32) < bits(0, 16) {
                            assert_eq!(bits(25, 1), 0, "only forward");
                            pc = pc - 1 + bits(18, 7) as usize;
                        }
                    }
                    1 => pc = bits(2, 11) as usize,
                    other => panic!("branch {other}"),
                },
                13 => reg[d] = memory[reg[s] as usize + bits(10, 11) as usize] as u16,
                6 => {
                    let address = reg[s] as usize + bits(10, 11) as usize;
                    assert!(address == RESULT || address == COUNT);
                    memory[address] = 0xabcd0000 | reg[d] as u32; // Hardware ST adds upper metadata.
                }
                11 => halted = true,
                other => panic!("opcode {other}"),
            }
        }
    }
    assert!(!timer);
    Outcome { result: memory[RESULT] & 0xffff, samples: memory[COUNT] & 0xffff, ticks }
}
#[test]
fn only_a_hold_of_500_ms_is_confirmed() {
    for pin in [0, 3, 15, 21] {
        for level in [0, 1] {
            let held = run(pin, level, 60, 1000);
            assert!(held.result == Confirmed as u32 && held.samples == 50 && held.ticks == 50);
            let short_tap = run(pin, level, 10, 1000);
            assert!(short_tap.result == Cancelled as u32 && short_tap.samples == 9 && short_tap.ticks == 10);
            let early = run(pin, level, 49, 1000);
            assert!(early.result == Cancelled as u32 && early.ticks == 49);
            let repress = run(pin, level, 10, 15);
            assert!(repress.result == Cancelled as u32 && repress.ticks == 10);
            let released = run(pin, level, 1, 1000);
            assert!(released.result == Cancelled as u32 && released.samples == 0);
        }
    }
}

#[test]
fn prepare_arms_only_valid_buttons() {
    let _g = fake::start();
    assert_eq!(wake_button_sampler_prepare(3, 1), Ok(()));
    let armed = fake::ulp::armed().unwrap();
    assert_eq!((armed.gpio, armed.period_us), (3, 10000));
    assert_eq!(armed.program, wake_button_program(3, 1));
    assert_eq!((ulp::read(RESULT), ulp::read(COUNT)), (Pending as u32, 0));
    // No button: no error, and nothing stays armed.
    assert_eq!(wake_button_sampler_prepare(-1, 0), Ok(()));
    assert_eq!(fake::ulp::armed(), None);
    for (gpio, level) in [(22, 0), (3, 2), (3, -1)] {
        assert_eq!(wake_button_sampler_prepare(gpio, level), Err(EspErr::INVALID_ARG));
        assert_eq!(fake::ulp::armed(), None);
    }
}
#[test]
fn result_and_finish() {
    let _g = fake::start();
    // The stub did not run, or did not start the program.
    assert_eq!(wake_button_sampler_result(), Unavailable);
    wake_button_sampler_finish(&Wdt::new(c"test"));
    assert_eq!(pm_hal::time::now_us(), 0);
    // The upper half is metadata of the ULP. Unknown values are not a hold.
    for (word, expected) in
        [(0xabcd0002, Confirmed), (0xabcd0003, Cancelled), (1, Pending), (0, Cancelled), (9, Cancelled)]
    {
        fake::ulp::start(&[(RESULT, word)]);
        assert_eq!(wake_button_sampler_result(), expected);
    }
    // A verdict ends the wait at once; no verdict within 600 ms is a release.
    fake::ulp::start(&[(RESULT, 0xabcd0002), (COUNT, 0xabcd0032)]);
    wake_button_sampler_finish(&Wdt::new(c"test"));
    assert_eq!(pm_hal::time::now_us(), 100);
    assert!(fake::log::lines().last().unwrap().ends_with("PUBREMOTE-WAKE: ULP hold result=2 samples=50\n"));
    fake::time::set_us(0);
    fake::ulp::start(&[(RESULT, 1), (COUNT, 7)]);
    wake_button_sampler_finish(&Wdt::new(c"test"));
    assert_eq!(pm_hal::time::now_us(), 600_100);
    assert_eq!(wake_button_sampler_result(), Cancelled);
    assert!(fake::log::lines().last().unwrap().ends_with("ULP hold result=3 samples=7\n"));
}

/// Registers in memory, and every write in order.
#[derive(Default)]
struct Recorder {
    registers: RefCell<BTreeMap<u32, u32>>,
    writes: RefCell<Vec<(u32, u32)>>,
    delays: RefCell<Vec<u32>>,
}
impl Recorder {
    fn with(registers: &[(u32, u32)]) -> Self {
        let recorder = Recorder::default();
        recorder.registers.borrow_mut().extend(registers.iter().copied());
        recorder
    }
}
impl Bus for Recorder {
    fn read(&self, address: u32) -> u32 {
        self.registers.borrow().get(&address).copied().unwrap_or(0)
    }
    fn write(&self, address: u32, value: u32) {
        self.registers.borrow_mut().insert(address, value);
        self.writes.borrow_mut().push((address, value));
    }
    fn delay_us(&self, us: u32) {
        self.delays.borrow_mut().push(us);
    }
}

#[test]
fn pad_registers_are_those_of_the_idf() {
    let golden = include_str!("../../../tests/golden/rtc_pads.txt");
    let mut pads = 0;
    for line in golden.lines() {
        let parse = |(n, text): (usize, &str)| {
            let decimal = n == 0 || n == 3; // The GPIO and the function shift.
            u32::from_str_radix(text, if decimal { 10 } else { 16 }).unwrap()
        };
        let f: Vec<u32> = line.split_whitespace().enumerate().map(parse).collect();
        let gpio = f[0];
        assert_eq!(f[1], pad::register(gpio));
        assert_eq!((f[2], f[3], f[4]), (pad::MUX_SEL, pad::FUN_SEL_S, pad::FUN_IE), "{line}");
        assert_eq!((f[5], f[6], f[7]), (pad::PULL_UP, pad::PULL_DOWN, pad::SLP_SEL), "{line}");
        assert_eq!(f[8], pad::hold(gpio));
        pads += 1;
    }
    assert_eq!(pads, 22);
}
#[test]
fn restore_connects_the_input_before_the_hold_ends() {
    for pin in [0, 3, 15, 21] {
        for pull in [pad::PULL_UP, pad::PULL_DOWN] {
            // The other bits of the pad register belong to other functions; only
            // the function select and the sleep select are cleared.
            let before = pull | 3 << pad::FUN_SEL_S | pad::SLP_SEL;
            let setup = Recorder::with(&[(pad::register(pin), before)]);
            let sampler = Sampler::for_pad(&setup, pin);
            assert_eq!(sampler.pad_config, pull | 1 << 19 | 1 << 13);
            assert_eq!((sampler.pin_mask, sampler.hold_mask), (1 << pin, 1 << pin));

            let hold = sampler.hold_mask | 1 << 14;
            let bus = Recorder::with(&[(SENS_SAR_PERI_CLK_GATE_CONF_REG, 0x40), (RTC_CNTL_PAD_HOLD_REG, hold)]);
            restore_wake_button_input(&bus, &sampler);
            let expected = [
                (SENS_SAR_PERI_CLK_GATE_CONF_REG, 0x40 | SENS_IOMUX_CLK_EN),
                (pad::register(pin), sampler.pad_config),
                (RTC_GPIO_ENABLE_W1TC_REG, sampler.pin_mask << RTC_GPIO_ENABLE_W1TC_S),
                (RTC_CNTL_PAD_HOLD_REG, hold & !sampler.hold_mask),
            ];
            assert_eq!(*bus.writes.borrow(), expected);
        }
    }
}
/// Not in the C tests: the rest of the stub, `ulp_run` of ESP-IDF.
#[test]
fn stub_starts_the_program_only_after_a_button_wake() {
    let armed =
        Sampler { prepared: SAMPLER_MAGIC, started: SAMPLER_MAGIC, ..Sampler::for_pad(&Recorder::default(), 3) };
    let woken = [
        (RTC_CNTL_SLP_WAKEUP_CAUSE_REG, EXT_EVENT1_TRIG),
        (RTC_CNTL_EXT_WAKEUP1_STATUS_REG, 1 << 3),
        (RTC_CNTL_ULP_CP_TIMER_REG, 0x8000_0123),
        (RTC_CNTL_ULP_CP_CTRL_REG, 0x4000_0001),
        (RTC_CNTL_COCPU_CTRL_REG, 0x0100_0002),
    ];
    let bus = Recorder::with(&woken);
    let mut sampler = armed;
    start_after_button_wake(&bus, &mut sampler);
    assert_eq!(sampler.started, SAMPLER_MAGIC);
    assert_eq!(*bus.delays.borrow(), [20, 10]);
    let expected = [
        (RTC_CNTL_ULP_CP_CTRL_REG, 0x6000_0001), // Reset.
        (RTC_CNTL_ULP_CP_CTRL_REG, 0x4000_0001),
        (RTC_CNTL_ULP_CP_TIMER_REG, 0x0000_0123), // Timer off.
        (RTC_CNTL_ULP_CP_TIMER_REG, 0x0000_0000), // Entry point 0.
        (RTC_CNTL_COCPU_CTRL_REG, 0x0180_0002),   // The timer starts the ULP FSM.
        (RTC_CNTL_ULP_CP_CTRL_REG, 0x5000_0001),  // Clock on.
        (RTC_CNTL_COCPU_CTRL_REG, 0x0080_0002),
        (RTC_CNTL_COCPU_CTRL_REG, 0x0880_0002),
        (RTC_CNTL_INT_CLR_REG, 1 << 13 | 1 << 17 | 1 << 5),
        (RTC_CNTL_ULP_CP_CTRL_REG, 0x1000_0001), // Started by the timer, not by software.
        (RTC_CNTL_ULP_CP_TIMER_REG, 0x8000_0000),
    ];
    assert_eq!(bus.writes.borrow()[4..], expected);

    // Not armed, another wake source, or another pin: nothing is touched.
    for (prepared, cause, pins) in [
        (0, EXT_EVENT1_TRIG, 1 << 3),
        (SAMPLER_MAGIC, EXT_EVENT0_TRIG, 1 << 3),
        (SAMPLER_MAGIC, EXT_EVENT1_TRIG, 1 << 14),
    ] {
        let bus = Recorder::with(&[(RTC_CNTL_SLP_WAKEUP_CAUSE_REG, cause), (RTC_CNTL_EXT_WAKEUP1_STATUS_REG, pins)]);
        let mut sampler = Sampler { prepared, ..armed };
        start_after_button_wake(&bus, &mut sampler);
        assert_eq!(sampler.started, 0);
        assert!(bus.writes.borrow().is_empty());
    }
}
