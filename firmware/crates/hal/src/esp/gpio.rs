//! GPIO by pin number, as the ESP-IDF `gpio` driver. Uses the registers, because the pin types of
//! `esp-hal` release a hold and reconnect the pad when they are created.
use super::sync::Critical;
use crate::{Edge, EspErr, EspResult, Mode, Pull};
use alloc::boxed::Box;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use esp_hal::{
    interrupt::{self, InterruptHandler, Priority},
    peripherals::{GPIO, IO_MUX, Interrupt, LPWR, RTC_IO, USB_DEVICE},
};

/// The GPIO matrix output that follows the GPIO output register.
const SIGNAL_GPIO_OUT: u16 = 256;
const FUNCTION_GPIO: u8 = 1;
/// Interrupt goes to core 0, where the service is installed.
const CORE0_INTERRUPT: u8 = 1;

/// True for a GPIO that exists on the ESP32-S3.
pub fn is_valid(pin: i32) -> bool {
    (0..=48).contains(&pin) && !(22..=25).contains(&pin)
}
/// True for an RTC pad, which can wake the chip from deep sleep.
pub fn is_rtc(pin: i32) -> bool {
    (0..=21).contains(&pin)
}

fn input(pin: usize, on: bool) {
    IO_MUX::regs().gpio(pin).modify(|_, w| w.fun_ie().bit(on));
}
fn output(pin: usize, on: bool) {
    let gpio = GPIO::regs();
    let bit = 1 << (pin % 32);
    // SAFETY: the set and clear registers only change the given pin.
    unsafe {
        match (pin < 32, on) {
            (true, true) => gpio.enable_w1ts().write(|w| w.bits(bit)),
            (true, false) => gpio.enable_w1tc().write(|w| w.bits(bit)),
            (false, true) => gpio.enable1_w1ts().write(|w| w.bits(bit)),
            (false, false) => gpio.enable1_w1tc().write(|w| w.bits(bit)),
        };
        // The output register drives the pad, and the enable register its direction.
        gpio.func_out_sel_cfg(pin).write(|w| w.out_sel().bits(SIGNAL_GPIO_OUT).oen_sel().set_bit());
    }
}
/// Gives an RTC pad back to the digital IO MUX.
fn rtc_deinit(pin: usize) {
    let rtc = RTC_IO::regs();
    match pin {
        0..=14 => rtc.touch_pad(pin).modify(|_, w| w.mux_sel().clear_bit()),
        15 => rtc.xtal_32p_pad().modify(|_, w| w.mux_sel().clear_bit()),
        16 => rtc.xtal_32n_pad().modify(|_, w| w.mux_sel().clear_bit()),
        17..=18 => rtc.pad_dac(pin - 17).modify(|_, w| w.mux_sel().clear_bit()),
        19 => rtc.rtc_pad19().modify(|_, w| w.mux_sel().clear_bit()),
        20 => rtc.rtc_pad20().modify(|_, w| w.mux_sel().clear_bit()),
        21 => rtc.rtc_pad21().modify(|_, w| w.mux_sel().clear_bit()),
        _ => return,
    };
}
fn select_gpio(pin: usize) {
    // After every reset the USB transceiver drives these two pads, with a pull-up on D+. Boards with a UART console
    // leave them to the user, and without this they do not work as an axis or a button.
    if let 19 | 20 = pin {
        USB_DEVICE::regs().conf0().modify(|_, w| w.usb_pad_enable().clear_bit());
    }
    rtc_deinit(pin);
    // SAFETY: function 1 is GPIO for every pad.
    IO_MUX::regs().gpio(pin).modify(|_, w| unsafe { w.mcu_sel().bits(FUNCTION_GPIO) });
}
fn set_edge(pin: usize, edge: Edge) {
    let kind = match edge {
        Edge::None => 0,
        Edge::Rising => 1,
        Edge::Falling => 2,
        Edge::Any => 3,
    };
    // SAFETY: 0 to 3 are valid types.
    GPIO::regs().pin(pin).modify(|_, w| unsafe { w.int_type().bits(kind) });
}

/// Sets up one pin.
pub fn config(pin: i32, mode: Mode, pull: Pull, edge: Edge) -> EspResult {
    if !is_valid(pin) {
        return Err(EspErr::INVALID_ARG);
    }
    let n = pin as usize;
    set_mode(pin, mode);
    set_pull(pin, pull);
    set_edge(n, edge);
    intr_enable(pin, edge != Edge::None);
    select_gpio(n);
    Ok(())
}
/// Makes the pin a plain GPIO with a pull-up, input and output off.
pub fn reset_pin(pin: i32) {
    if !is_valid(pin) {
        return;
    }
    intr_enable(pin, false);
    set_mode(pin, Mode::Disabled);
    set_pull(pin, Pull::Up);
    select_gpio(pin as usize);
}
pub fn set_mode(pin: i32, mode: Mode) {
    if !is_valid(pin) {
        return;
    }
    let n = pin as usize;
    input(n, matches!(mode, Mode::Input | Mode::InputOutput));
    output(n, matches!(mode, Mode::Output | Mode::InputOutput));
    GPIO::regs().pin(n).modify(|_, w| w.pad_driver().clear_bit());
}
pub fn set_pull(pin: i32, pull: Pull) {
    if is_valid(pin) {
        IO_MUX::regs()
            .gpio(pin as usize)
            .modify(|_, w| w.fun_wpu().bit(pull == Pull::Up).fun_wpd().bit(pull == Pull::Down));
    }
}
#[esp_hal::ram]
pub fn set_level(pin: i32, level: bool) {
    let gpio = GPIO::regs();
    let bit = 1 << (pin as u32 % 32);
    // SAFETY: the set and clear registers only change the given pin.
    unsafe {
        match (pin, level) {
            (0..=31, true) => gpio.out_w1ts().write(|w| w.bits(bit)),
            (0..=31, false) => gpio.out_w1tc().write(|w| w.bits(bit)),
            (32..=48, true) => gpio.out1_w1ts().write(|w| w.bits(bit)),
            (32..=48, false) => gpio.out1_w1tc().write(|w| w.bits(bit)),
            _ => return,
        };
    }
}
#[esp_hal::ram]
pub fn level(pin: i32) -> bool {
    let gpio = GPIO::regs();
    match pin {
        0..=31 => gpio.in_().read().bits() >> pin & 1 != 0,
        32..=48 => gpio.in1().read().bits() >> (pin - 32) & 1 != 0,
        _ => false,
    }
}

/// Guards the hold registers, which are shared by all pins.
static HOLD: Critical<()> = Critical::new(());
/// Latches the pad so it keeps its state, also in deep sleep.
pub fn hold(pin: i32, on: bool) {
    let rtc = LPWR::regs();
    let change = |bits: u32, bit: i32| if on { bits | 1 << bit } else { bits & !(1 << bit) };
    HOLD.with(|()| {
        // SAFETY: only the bit of this pad changes.
        unsafe {
            if is_rtc(pin) {
                rtc.pad_hold().modify(|r, w| w.bits(change(r.bits(), pin)));
            } else if is_valid(pin) {
                rtc.dig_pad_hold().modify(|r, w| w.bits(change(r.bits(), pin - 21)));
            }
        }
    });
}
/// Hold for the digital pads during deep sleep.
pub fn deep_sleep_hold(on: bool) {
    HOLD.with(|()| {
        LPWR::regs().dig_iso().modify(|_, w| {
            if on {
                w.dg_pad_force_unhold().clear_bit();
            }
            w.dg_pad_autohold_en().bit(on)
        });
    });
}

type Handler = dyn Fn() + Send + Sync;
struct Service {
    handlers: [Option<&'static Handler>; 49],
    /// The pin whose handler runs now.
    running: Option<usize>,
}
static SERVICE: Critical<Service> = Critical::new(Service { handlers: [None; 49], running: None });

#[esp_hal::ram]
extern "C" fn on_interrupt() {
    let gpio = GPIO::regs();
    let pending = gpio.pcpu_int().read().bits() as u64 | (gpio.pcpu_int1().read().bits() as u64) << 32;
    for pin in (0..49).filter(|pin| pending >> pin & 1 != 0) {
        // Cleared before the handler runs, so an edge during the handler is not lost.
        // SAFETY: only clears the bit of this pin.
        unsafe {
            if pin < 32 {
                gpio.status_w1tc().write(|w| w.bits(1 << pin));
            } else {
                gpio.status1_w1tc().write(|w| w.bits(1 << (pin - 32)));
            }
        }
        let handler = SERVICE.with(|s| {
            s.running = Some(pin);
            s.handlers[pin]
        });
        if let Some(handler) = handler {
            handler();
        }
        SERVICE.with(|s| s.running = None);
    }
}
/// Installs the shared per-pin interrupt service on the calling core, which must be core 0.
pub fn install_isr_service() -> EspResult {
    interrupt::bind_handler(Interrupt::GPIO, InterruptHandler::new(on_interrupt, Priority::Priority1));
    Ok(())
}
/// Adds an interrupt handler for `pin` and enables its interrupt. The handler
/// must be short and may only call `*_from_isr` functions.
pub fn isr_add(pin: i32, handler: impl Fn() + Send + Sync + 'static) -> EspResult {
    if !is_valid(pin) {
        return Err(EspErr::INVALID_ARG);
    }
    intr_enable(pin, false);
    replace_handler(pin as usize, Some(Box::leak(Box::new(handler))));
    intr_enable(pin, true);
    Ok(())
}
pub fn isr_remove(pin: i32) {
    if is_valid(pin) {
        intr_enable(pin, false);
        replace_handler(pin as usize, None);
    }
}
fn replace_handler(pin: usize, new: Option<&'static Handler>) {
    let old = SERVICE.with(|s| core::mem::replace(&mut s.handlers[pin], new));
    if let Some(old) = old {
        // It may still run on the other core. A handler never removes itself.
        while SERVICE.with(|s| s.running == Some(pin)) {}
        // SAFETY: `isr_add` leaked this box, and nothing refers to it any more.
        drop(unsafe { Box::from_raw(old as *const Handler as *mut Handler) });
    }
}
#[esp_hal::ram]
pub fn intr_enable(pin: i32, on: bool) {
    if !is_valid(pin) {
        return;
    }
    let n = pin as usize;
    let gpio = GPIO::regs();
    if on {
        // SAFETY: only clears an old event of this pin.
        unsafe {
            if n < 32 {
                gpio.status_w1tc().write(|w| w.bits(1 << n));
            } else {
                gpio.status1_w1tc().write(|w| w.bits(1 << (n - 32)));
            }
        }
    }
    // SAFETY: bit 0 is the interrupt of core 0.
    gpio.pin(n).modify(|_, w| unsafe { w.int_ena().bits(if on { CORE0_INTERRUPT } else { 0 }) });
}

/// Edges that [`wait_for_edge`] has not reported yet.
static EDGES: [Signal<CriticalSectionRawMutex, ()>; 49] = [const { Signal::new() }; 49];
/// Waits for an edge on an input pin. From the first call on, an edge between two calls is remembered, so
/// the next call returns at once. [`isr_remove`] ends that and forgets the edge. Only one task can wait
/// for a pin.
pub async fn wait_for_edge(pin: i32, edge: Edge) -> EspResult {
    if !is_valid(pin) {
        return Err(EspErr::INVALID_ARG);
    }
    let n = pin as usize;
    if SERVICE.with(|s| s.handlers[n].is_none()) {
        EDGES[n].reset();
        set_edge(n, edge);
        isr_add(pin, move || EDGES[n].signal(()))?;
    }
    EDGES[n].wait().await;
    Ok(())
}
