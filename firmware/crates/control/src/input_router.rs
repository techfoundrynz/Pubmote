//! Up/down defaults to focus traversal; double-press defaults to Escape/back.
//! Clicks reach Slint as Return instead, and long press stays with power management so no screen
//! can take power-off. Screens claim in their setup hook; defaults are restored on every screen
//! change. Double-hold (click, then press and hold) has no default and fires well before the long
//! press.
use pm_hal::{sync::Critical, time};
use pm_settings::records::is_pocket_mode_enabled;

pm_core::c_enum! {
    pub enum InputAction {
        DoublePress = 0, DoubleHold = 1, StickUp = 2, StickDown = 3, StickLeft = 4, StickRight = 5,
        /// The roles of `button2` and `button3`.
        Menu = 6, NextStat = 7,
    }
}
pub type InputActionCb = fn();

/// Fires on the edge, then every `interval_ms` once `delay_ms` has passed. An interval of 0 fires
/// once per deflection.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct InputRepeat {
    pub delay_ms: u16,
    pub interval_ms: u16,
}
pub const INPUT_ONCE: InputRepeat = InputRepeat { delay_ms: 0, interval_ms: 0 };

// Hysteresis so a stick near the threshold doesn't chatter
const STICK_ENGAGE: f32 = 0.45;
const STICK_RELEASE: f32 = 0.2;

#[derive(Clone, Copy)]
struct Binding {
    cb: Option<InputActionCb>,
    repeat: InputRepeat,
}
const UNBOUND: Binding = Binding { cb: None, repeat: INPUT_ONCE };

/// A deflection that already fired. Survives screen changes so a stick held through a transition
/// doesn't fire on arrival.
#[derive(Clone, Copy)]
struct Axis {
    latch: Option<InputAction>,
    next_repeat_us: i64,
}

#[derive(Clone, Copy)]
struct State {
    defaults: [Binding; InputAction::COUNT],
    current: [Binding; InputAction::COUNT],
    forwards_to_board: bool,
    board_forwarding_requested: bool,
    overlay: bool,
}

/// Bindings are changed by the UI task and used by the UI and the button timer. Handlers run
/// without the lock, so they may claim or restore bindings.
static STATE: Critical<State> = Critical::new(State {
    defaults: [UNBOUND; InputAction::COUNT],
    current: [UNBOUND; InputAction::COUNT],
    forwards_to_board: false,
    board_forwarding_requested: false,
    overlay: false,
});
static X_AXIS: Critical<Axis> = Critical::new(Axis { latch: None, next_repeat_us: 0 });
static Y_AXIS: Critical<Axis> = Critical::new(Axis { latch: None, next_repeat_us: 0 });

pub fn input_router_set_default(action: InputAction, cb: Option<InputActionCb>, repeat: InputRepeat) {
    STATE.with(|s| {
        let i = action as usize;
        s.defaults[i] = Binding { cb, repeat };
        if s.current[i].cb.is_none() {
            s.current[i] = s.defaults[i];
        }
    });
}
pub fn input_router_claim(action: InputAction, cb: Option<InputActionCb>, repeat: InputRepeat) {
    STATE.with(|s| s.current[action as usize] = Binding { cb, repeat });
}
pub fn input_router_restore_defaults() {
    STATE.with(|s| {
        s.current = s.defaults;
        s.forwards_to_board = false;
        s.board_forwarding_requested = false;
    });
}
/// Something covers the page and takes its input, also after a screen change. The stick moves the focus, and each press
/// and release of the button goes out at once.
pub fn input_router_set_overlay(overlay: bool) {
    STATE.with(|s| s.overlay = overlay);
}
fn binding(action: InputAction) -> Binding {
    use InputAction::*;
    STATE.with(|s| match action {
        _ if !s.overlay => s.current[action as usize],
        DoublePress | DoubleHold => UNBOUND,
        _ => s.defaults[action as usize],
    })
}
/// True if a handler ran.
pub fn input_router_dispatch(action: InputAction) -> bool {
    let cb = binding(action).cb;
    if let Some(cb) = cb {
        cb();
    }
    cb.is_some()
}
pub fn input_router_is_claimed(action: InputAction) -> bool {
    binding(action).cb.is_some()
}
/// Cleared on every screen change; forwarding waits for a calibrated neutral stick sample after
/// the claim.
pub fn input_router_claim_board_forwarding() {
    STATE.with(|s| {
        s.board_forwarding_requested = true;
        s.forwards_to_board = false;
    });
}
/// Also honours pocket mode.
pub fn input_router_forwards_to_board() -> bool {
    STATE.with(|s| s.forwards_to_board && !s.overlay) && !is_pocket_mode_enabled()
}

fn axis_action(
    value: f32,
    latch: Option<InputAction>,
    negative: InputAction,
    positive: InputAction,
) -> Option<InputAction> {
    if latch == Some(positive) {
        return (value > STICK_RELEASE).then_some(positive);
    }
    if latch == Some(negative) {
        return (value < -STICK_RELEASE).then_some(negative);
    }
    if value > STICK_ENGAGE {
        Some(positive)
    } else if value < -STICK_ENGAGE {
        Some(negative)
    } else {
        None
    }
}
fn drive_axis(value: f32, negative: InputAction, positive: InputAction, axis: &Critical<Axis>, now_us: i64) {
    let Axis { latch, next_repeat_us } = axis.get();
    let action = axis_action(value, latch, negative, positive);
    if action != latch {
        axis.with(|a| a.latch = action);
        if let Some(action) = action
            && input_router_dispatch(action)
        {
            // Read after the handler, which may have claimed another repeat rate.
            let delay_ms = binding(action).repeat.delay_ms;
            axis.with(|a| a.next_repeat_us = now_us + delay_ms as i64 * 1000);
        }
        return;
    }
    let Some(action) = action else { return };
    if binding(action).repeat.interval_ms == 0 {
        return;
    }
    if now_us >= next_repeat_us {
        input_router_dispatch(action);
        let interval_ms = binding(action).repeat.interval_ms;
        axis.with(|a| a.next_repeat_us = now_us + interval_ms as i64 * 1000);
    }
}
/// Call at a steady rate from a UI-priority task, never the control input task.
/// Positive `y` is UP (throttle).
pub fn input_router_poll_stick(x: f32, y: f32) {
    // Navigation can return to Stats with the stick still held. Require the
    // calibrated deadband (exact zero), rather than the UI release threshold,
    // before sending that stick to the board.
    STATE.with(|s| {
        if s.board_forwarding_requested && !s.forwards_to_board && x == 0.0 && y == 0.0 {
            s.forwards_to_board = true;
        }
    });
    let now_us = time::now_us();
    drive_axis(x, InputAction::StickLeft, InputAction::StickRight, &X_AXIS, now_us);
    drive_axis(y, InputAction::StickDown, InputAction::StickUp, &Y_AXIS, now_us);
}
