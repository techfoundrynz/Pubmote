//! When the stick moves the menu and when it goes to the board.
use pm_control::input_router::*;
use pm_hal::fake;
use pm_settings::{state::settings_set_pocket_mode, types::PocketMode};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

static UP_CALLS: AtomicI32 = AtomicI32::new(0);
fn up() {
    UP_CALLS.fetch_add(1, SeqCst);
}
fn up_calls() -> i32 {
    UP_CALLS.load(SeqCst)
}

#[test]
fn input_router() {
    let _g = fake::start();
    settings_set_pocket_mode(PocketMode::Disabled);
    let repeat = InputRepeat { delay_ms: 750, interval_ms: 500 };
    input_router_set_default(InputAction::StickUp, Some(up), repeat);
    input_router_restore_defaults();
    input_router_poll_stick(0.0, 1.0);
    assert_eq!(up_calls(), 1);
    fake::time::set_us(750_000);
    input_router_poll_stick(0.0, 1.0);
    assert_eq!(up_calls(), 2);

    // Returning to Stats while holding Up cannot forward the navigation input.
    input_router_restore_defaults();
    input_router_claim(InputAction::StickUp, None, INPUT_ONCE);
    input_router_claim_board_forwarding();
    input_router_poll_stick(0.0, 1.0);
    assert!(!input_router_forwards_to_board());
    assert_eq!(up_calls(), 2); // held stick never fires again on screen arrival
    input_router_poll_stick(0.0, 0.1);
    assert!(!input_router_forwards_to_board()); // below UI threshold isn't neutral
    input_router_poll_stick(0.1, 0.0);
    assert!(!input_router_forwards_to_board()); // both calibrated axes must be zero
    input_router_poll_stick(0.0, -1.0);
    assert!(!input_router_forwards_to_board());
    input_router_poll_stick(0.0, 0.0);
    assert!(input_router_forwards_to_board());
    input_router_poll_stick(0.0, 1.0);
    assert!(input_router_forwards_to_board()); // later riding input is forwarded
    settings_set_pocket_mode(PocketMode::Enabled);
    assert!(!input_router_forwards_to_board());
    settings_set_pocket_mode(PocketMode::Disabled);
    assert!(input_router_forwards_to_board());

    input_router_restore_defaults();
    input_router_poll_stick(0.0, 0.0);
    assert!(!input_router_forwards_to_board()); // neutral alone cannot claim Stats
    input_router_claim_board_forwarding();
    assert!(!input_router_forwards_to_board()); // each claim requires a fresh sample
    input_router_poll_stick(0.0, 0.0);
    assert!(input_router_forwards_to_board());

    // An overlay takes the input of the page, also after a screen change.
    input_router_claim(InputAction::StickUp, None, INPUT_ONCE);
    input_router_claim(InputAction::DoublePress, Some(up), INPUT_ONCE);
    input_router_set_overlay(true);
    assert!(!input_router_forwards_to_board() && !input_router_is_claimed(InputAction::DoublePress));
    assert!(input_router_dispatch(InputAction::StickUp));
    input_router_restore_defaults();
    input_router_claim(InputAction::StickUp, None, INPUT_ONCE);
    assert!(input_router_dispatch(InputAction::StickUp));
    input_router_set_overlay(false);
    assert!(!input_router_dispatch(InputAction::StickUp));
    assert_eq!(up_calls(), 4);
}
