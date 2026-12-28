//! Starts the ULP button sampler from the deep-sleep wake stub.
//!
//! The register sequences are here, apart from `esp/`, so the tests can check
//! them on a recording bus. On the device they run in the wake stub, before
//! flash works: every function is `inline(always)` and calls nothing else.

pub const RTC_CNTL_INT_CLR_REG: u32 = 0x6000_804C;
pub const RTC_CNTL_PAD_HOLD_REG: u32 = 0x6000_80D8;
pub const RTC_CNTL_EXT_WAKEUP1_STATUS_REG: u32 = 0x6000_80E4;
pub const RTC_CNTL_ULP_CP_TIMER_REG: u32 = 0x6000_80FC;
pub const RTC_CNTL_ULP_CP_CTRL_REG: u32 = 0x6000_8100;
pub const RTC_CNTL_COCPU_CTRL_REG: u32 = 0x6000_8104;
pub const RTC_CNTL_SLP_WAKEUP_CAUSE_REG: u32 = 0x6000_8130;
pub const RTC_GPIO_ENABLE_W1TC_REG: u32 = 0x6000_8414;
pub const RTC_GPIO_ENABLE_W1TC_S: u32 = 10;
pub const SENS_SAR_PERI_CLK_GATE_CONF_REG: u32 = 0x6000_8904;
pub const SENS_IOMUX_CLK_EN: u32 = 1 << 31;
/// Bit of a wake by EXT1 in the cause register and in the wake enable mask.
pub const EXT_EVENT1_TRIG: u32 = 1 << 1;
pub const EXT_EVENT0_TRIG: u32 = 1 << 0;
const WAKEUP1_STATUS_MASK: u32 = 0x3F_FFFF;

const ULP_CP_SLP_TIMER_EN: u32 = 1 << 31; // TIMER
const ULP_CP_PC_INIT: u32 = 0x7FF; // TIMER
const ULP_CP_FORCE_START_TOP: u32 = 1 << 30; // CTRL
const ULP_CP_RESET: u32 = 1 << 29; // CTRL
const ULP_CP_CLK_FO: u32 = 1 << 28; // CTRL
const COCPU_CLKGATE_EN: u32 = 1 << 27; // COCPU
const COCPU_DONE_FORCE: u32 = 1 << 24; // COCPU
const COCPU_SEL: u32 = 1 << 23; // COCPU
const COCPU_TRAP_INT_CLR: u32 = 1 << 17;
const COCPU_INT_CLR: u32 = 1 << 13;
const ULP_CP_INT_CLR: u32 = 1 << 5;

pub const SAMPLER_MAGIC: u32 = 0x5741_4B45;

/// The bits of an RTC pad register. They are the same for all 22 pads.
pub mod pad {
    pub const FUN_IE: u32 = 1 << 13;
    pub const SLP_SEL: u32 = 1 << 16;
    pub const FUN_SEL_S: u32 = 17;
    pub const MUX_SEL: u32 = 1 << 19;
    pub const PULL_UP: u32 = 1 << 27;
    pub const PULL_DOWN: u32 = 1 << 28;
    pub const fn register(gpio: u32) -> u32 {
        0x6000_8484 + 4 * gpio
    }
    /// In `RTC_CNTL_PAD_HOLD_REG`.
    pub const fn hold(gpio: u32) -> u32 {
        1 << gpio
    }
}

pub trait Bus {
    fn read(&self, address: u32) -> u32;
    fn write(&self, address: u32, value: u32);
    fn delay_us(&self, us: u32);
}
#[inline(always)]
fn set(bus: &impl Bus, address: u32, mask: u32) {
    bus.write(address, bus.read(address) | mask);
}
#[inline(always)]
fn clear(bus: &impl Bus, address: u32, mask: u32) {
    bus.write(address, bus.read(address) & !mask);
}

/// Kept in RTC memory through deep sleep.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(C)]
pub struct Sampler {
    pub prepared: u32,
    pub started: u32,
    pub pin_mask: u32,
    pub pad_reg: u32,
    pub pad_config: u32,
    pub hold_mask: u32,
}
impl Sampler {
    pub const fn new() -> Self {
        Sampler { prepared: 0, started: 0, pin_mask: 0, pad_reg: 0, pad_config: 0, hold_mask: 0 }
    }
    /// What the wake stub needs to know about the button pad. Reads its pulls,
    /// so set them before.
    pub fn for_pad(bus: &impl Bus, gpio: u32) -> Self {
        let pad_reg = pad::register(gpio);
        let keep = bus.read(pad_reg) & !(3 << pad::FUN_SEL_S | pad::SLP_SEL);
        Sampler {
            prepared: 0,
            started: 0,
            pin_mask: 1 << gpio,
            pad_reg,
            pad_config: keep | pad::MUX_SEL | pad::FUN_IE,
            hold_mask: pad::hold(gpio),
        }
    }
}

#[inline(always)]
pub fn restore_wake_button_input(bus: &impl Bus, sampler: &Sampler) {
    // RTC peripheral power-down resets the IOMUX clock and pad registers.
    // Restore the input before releasing HOLD so ULP sees a live button level.
    set(bus, SENS_SAR_PERI_CLK_GATE_CONF_REG, SENS_IOMUX_CLK_EN);
    bus.write(sampler.pad_reg, sampler.pad_config);
    bus.write(RTC_GPIO_ENABLE_W1TC_REG, sampler.pin_mask << RTC_GPIO_ENABLE_W1TC_S);
    clear(bus, RTC_CNTL_PAD_HOLD_REG, sampler.hold_mask);
}

/// The wake stub. Same register sequence as ESP-IDF's `ulp_run()`. The ULP runs
/// alongside the ROM bootloader and stops itself after its verdict.
#[inline(always)]
pub fn start_after_button_wake(bus: &impl Bus, sampler: &mut Sampler) {
    sampler.started = 0;
    if sampler.prepared != SAMPLER_MAGIC
        || bus.read(RTC_CNTL_SLP_WAKEUP_CAUSE_REG) & EXT_EVENT1_TRIG == 0
        || bus.read(RTC_CNTL_EXT_WAKEUP1_STATUS_REG) & WAKEUP1_STATUS_MASK & sampler.pin_mask == 0
    {
        return;
    }
    restore_wake_button_input(bus, sampler);
    set(bus, RTC_CNTL_ULP_CP_CTRL_REG, ULP_CP_RESET);
    bus.delay_us(20);
    clear(bus, RTC_CNTL_ULP_CP_CTRL_REG, ULP_CP_RESET);
    clear(bus, RTC_CNTL_ULP_CP_TIMER_REG, ULP_CP_SLP_TIMER_EN);
    bus.delay_us(10);
    clear(bus, RTC_CNTL_ULP_CP_TIMER_REG, ULP_CP_PC_INIT); // Start at word 0.
    set(bus, RTC_CNTL_COCPU_CTRL_REG, COCPU_SEL);
    set(bus, RTC_CNTL_ULP_CP_CTRL_REG, ULP_CP_CLK_FO);
    clear(bus, RTC_CNTL_COCPU_CTRL_REG, COCPU_DONE_FORCE);
    set(bus, RTC_CNTL_COCPU_CTRL_REG, COCPU_CLKGATE_EN);
    bus.write(RTC_CNTL_INT_CLR_REG, COCPU_INT_CLR | COCPU_TRAP_INT_CLR | ULP_CP_INT_CLR);
    clear(bus, RTC_CNTL_ULP_CP_CTRL_REG, ULP_CP_FORCE_START_TOP);
    sampler.started = SAMPLER_MAGIC;
    set(bus, RTC_CNTL_ULP_CP_TIMER_REG, ULP_CP_SLP_TIMER_EN);
}

/// `ulp_timer_stop`: the program does not start again.
pub fn stop_timer(bus: &impl Bus) {
    clear(bus, RTC_CNTL_ULP_CP_TIMER_REG, ULP_CP_SLP_TIMER_EN);
}
pub fn stop_clock(bus: &impl Bus) {
    clear(bus, RTC_CNTL_ULP_CP_CTRL_REG, ULP_CP_CLK_FO);
}
