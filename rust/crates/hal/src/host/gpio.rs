use crate::{Edge, EspErr, EspResult, Mode, Pull};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use std::sync::Mutex;

/// What the fake remembers about one pin.
#[derive(Clone)]
pub struct Pin {
    pub mode: Mode,
    pub pull: Pull,
    pub edge: Edge,
    pub level: bool,
    pub held: bool,
    pub interrupts: bool,
}
impl Default for Pin {
    fn default() -> Self {
        Pin { mode: Mode::Disabled, pull: Pull::None, edge: Edge::None, level: false, held: false, interrupts: false }
    }
}
type Handler = Arc<dyn Fn() + Send + Sync>;
static PINS: Mutex<BTreeMap<i32, Pin>> = Mutex::new(BTreeMap::new());
static HANDLERS: Mutex<BTreeMap<i32, Handler>> = Mutex::new(BTreeMap::new());
static OPS: Mutex<Vec<(i32, Op)>> = Mutex::new(Vec::new());

/// One recorded call, for tests that check the order of pin changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Reset,
    Config(Mode, Pull, Edge),
    Mode(Mode),
    Pull(Pull),
    Level(bool),
    Hold(bool),
}
fn change(pin: i32, op: Op, f: impl FnOnce(&mut Pin)) {
    OPS.lock().unwrap().push((pin, op));
    f(PINS.lock().unwrap().entry(pin).or_default());
}
/// `gpio_config` for one pin.
pub fn config(pin: i32, mode: Mode, pull: Pull, edge: Edge) -> EspResult {
    change(pin, Op::Config(mode, pull, edge), |p| (p.mode, p.pull, p.edge) = (mode, pull, edge));
    Ok(())
}
pub fn reset_pin(pin: i32) {
    change(pin, Op::Reset, |p| {
        *p = Pin { mode: Mode::Input, pull: Pull::Up, held: p.held, level: p.level, ..Pin::default() }
    });
}
pub fn set_mode(pin: i32, mode: Mode) {
    change(pin, Op::Mode(mode), |p| p.mode = mode);
}
pub fn set_pull(pin: i32, pull: Pull) {
    change(pin, Op::Pull(pull), |p| p.pull = pull);
}
pub fn set_level(pin: i32, level: bool) {
    change(pin, Op::Level(level), |p| p.level = level);
}
pub fn level(pin: i32) -> bool {
    PINS.lock().unwrap().get(&pin).is_some_and(|p| p.level)
}
/// Latches the pad so it keeps its state, also in deep sleep.
pub fn hold(pin: i32, on: bool) {
    change(pin, Op::Hold(on), |p| p.held = on);
}
/// Hold for the digital pads during deep sleep.
pub fn deep_sleep_hold(on: bool) {
    OPS.lock().unwrap().push((ALL_PADS, Op::Hold(on)));
}
/// The pin number of `deep_sleep_hold` in the recorded calls.
pub const ALL_PADS: i32 = -1;
/// Installs the shared per-pin interrupt service.
pub fn install_isr_service() -> EspResult {
    Ok(())
}
/// Adds an interrupt handler for `pin` and enables its interrupt. The handler
/// must be short and may only call `*_from_isr` functions.
pub fn isr_add(pin: i32, handler: impl Fn() + Send + Sync + 'static) -> EspResult {
    HANDLERS.lock().unwrap().insert(pin, Arc::new(handler));
    PINS.lock().unwrap().entry(pin).or_default().interrupts = true;
    Ok(())
}
pub fn isr_remove(pin: i32) {
    HANDLERS.lock().unwrap().remove(&pin);
    PINS.lock().unwrap().entry(pin).or_default().interrupts = false;
}
pub fn intr_enable(pin: i32, on: bool) {
    PINS.lock().unwrap().entry(pin).or_default().interrupts = on;
}
/// True for a GPIO that exists on the ESP32-S3.
pub fn is_valid(pin: i32) -> bool {
    (0..=48).contains(&pin) && !(22..=25).contains(&pin)
}
/// True for an RTC pad, which can wake the chip from deep sleep.
pub fn is_rtc(pin: i32) -> bool {
    (0..=21).contains(&pin)
}

static EDGES: [Signal<CriticalSectionRawMutex, ()>; 49] = [const { Signal::new() }; 49];
/// Waits for an edge on an input pin. From the first call on, an edge between two calls is remembered, so
/// the next call returns at once. [`isr_remove`] ends that and forgets the edge. Only one task can wait
/// for a pin.
pub async fn wait_for_edge(pin: i32, edge: Edge) -> EspResult {
    if !is_valid(pin) {
        return Err(EspErr::INVALID_ARG);
    }
    let n = pin as usize;
    if !HANDLERS.lock().unwrap().contains_key(&pin) {
        EDGES[n].reset();
        PINS.lock().unwrap().entry(pin).or_default().edge = edge;
        isr_add(pin, move || EDGES[n].signal(()))?;
    }
    EDGES[n].wait().await;
    Ok(())
}
pub mod fake {
    use super::*;
    pub use super::{ALL_PADS, Op, Pin};
    pub fn reset() {
        PINS.lock().unwrap().clear();
        HANDLERS.lock().unwrap().clear();
        OPS.lock().unwrap().clear();
    }
    pub fn pin(pin: i32) -> Pin {
        PINS.lock().unwrap().get(&pin).cloned().unwrap_or_default()
    }
    /// Every recorded call since the last reset.
    pub fn ops() -> Vec<(i32, Op)> {
        OPS.lock().unwrap().clone()
    }
    /// Drives an input from outside and runs its interrupt handler if armed.
    pub fn drive(pin: i32, level: bool) {
        let fire = {
            let mut pins = PINS.lock().unwrap();
            let p = pins.entry(pin).or_default();
            let was = core::mem::replace(&mut p.level, level);
            p.interrupts
                && match p.edge {
                    Edge::None => false,
                    Edge::Rising => !was && level,
                    Edge::Falling => was && !level,
                    Edge::Any => was != level,
                }
        };
        if fire {
            let handler = HANDLERS.lock().unwrap().get(&pin).cloned();
            if let Some(handler) = handler {
                handler();
            }
        }
    }
}
