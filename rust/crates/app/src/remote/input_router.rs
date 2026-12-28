//! See `input_router.h` for the rules: screens claim actions in their setup
//! hook and defaults come back on every screen change.
c_enum! {
    pub enum InputAction {
        DoublePress = 0, DoubleHold = 1, StickUp = 2, StickDown = 3, StickLeft = 4, StickRight = 5,
    }
}
pub type InputActionCb = fn();
/// Fires on the edge, then every `interval_ms` once `delay_ms` has passed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct InputRepeat { pub delay_ms: u16, pub interval_ms: u16 }
pub const INPUT_ONCE: InputRepeat = InputRepeat { delay_ms: 0, interval_ms: 0 };
pub fn input_router_set_default(_action: InputAction, _cb: Option<InputActionCb>, _repeat: InputRepeat) { todo!() }
pub fn input_router_claim(_action: InputAction, _cb: Option<InputActionCb>, _repeat: InputRepeat) { todo!() }
pub fn input_router_restore_defaults() { todo!() }
/// True if a handler ran.
pub fn input_router_dispatch(_action: InputAction) -> bool { todo!() }
pub fn input_router_is_claimed(_action: InputAction) -> bool { todo!() }
pub fn input_router_poll_stick(_x: f32, _y: f32) { todo!() }
pub fn input_router_claim_board_forwarding() { todo!() }
pub fn input_router_forwards_to_board() -> bool { todo!() }
