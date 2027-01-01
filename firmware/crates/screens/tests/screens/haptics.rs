//! What the user feels: from a finger, the button or the stick to the vibration chip.
use super::support::*;
use pm_board::{HAPTIC_ENABLED, HOR_RES, VER_RES};
use pm_control::{
    input_router::{InputAction, input_router_dispatch},
    remoteinputs::{self, ButtonHooks, buttons_init, buttons_task},
};
use pm_core::haptic::HapticFeedbackPattern;
use pm_hal::{NvsValue, fake};
use pm_screens::ui::navigation::{ui_dispatch_activate, ui_dispatch_activate_edge};
use pm_services::haptic::*;
use pm_settings::{state::*, types::*};
use pm_ui::{Screen, UiState, slint::ComponentHandle};

const DRV_ADDR: u8 = 0x5A;
const CENTER: (f32, f32) = (HOR_RES as f32 / 2.0, VER_RES as f32 / 2.0);
const CLICK: &[u8] = &[1];
const TICK: &[u8] = &[26];
const NOTHING: &[u8] = &[];

struct Remote {
    app: App,
    seen: usize,
}
impl Remote {
    fn new() -> Remote {
        fake::i2c::attach(
            DRV_ADDR,
            Box::new(|_, read| {
                read.fill(0xE0);
                Ok(())
            }),
        );
        let app = App::new();
        fake::exec::spawn(haptic_task());
        // As in `tasks.rs` of the app.
        fake::exec::spawn(buttons_task(ButtonHooks {
            activity: || (),
            vibrate: haptic_tap,
            activate: ui_dispatch_activate,
            activate_edge: ui_dispatch_activate_edge,
        }));
        pm_hal::exec::block_on(haptic_init());
        remoteinputs::fake::reset();
        buttons_init();
        let mut remote = Remote { app, seen: 0 };
        remote.felt();
        remote
    }
    fn open(&mut self, screen: Screen) {
        self.app.open(screen);
        self.app.draw();
        assert_eq!(self.felt(), NOTHING);
    }
    /// The effects that the chip has played since the last call. Long enough for the next one not to be dropped.
    fn felt(&mut self) -> Vec<u8> {
        self.app.ui.advance_ms(400);
        let writes = fake::i2c::writes();
        let new = &writes[core::mem::replace(&mut self.seen, writes.len())..];
        new.iter().filter(|(address, w)| *address == DRV_ADDR && w[0] == 0x04).map(|(_, w)| w[1]).collect()
    }
    fn stick(&mut self, action: InputAction) -> Vec<u8> {
        input_router_dispatch(action);
        self.felt()
    }
    /// A short press of the real button, sampled by its task.
    fn press(&mut self) -> Vec<u8> {
        let pins = settings_snapshot().pins;
        let released = pins.btn1_active_level == 0;
        fake::gpio::drive(pins.btn1_gpio.into(), !released);
        self.app.ui.advance_ms(60);
        fake::gpio::drive(pins.btn1_gpio.into(), released);
        self.felt()
    }
}
/// Nothing at all on a board without a motor.
fn if_fitted(effects: &'static [u8]) -> &'static [u8] {
    if HAPTIC_ENABLED { effects } else { NOTHING }
}

#[test]
fn a_tap_clicks_and_a_scroll_does_not() {
    let _g = fake::start();
    let mut remote = Remote::new();
    remote.open(Screen::Menu);
    let (x, y) = CENTER;
    remote.app.ui.touch(&[(x, y), (x, y - 20.0), (x, y - 60.0), (x, y - 100.0)]);
    remote.app.assert_screen(Screen::Menu);
    assert_eq!(remote.felt(), NOTHING);

    remote.open(Screen::Settings);
    // A drag from one page to the next, over the controls.
    remote.app.ui.touch(&[(x * 1.8, y * 1.3), (x * 1.5, y * 1.3), (x * 0.4, y * 1.3), (x * 0.4, y * 1.3)]);
    assert_eq!(remote.felt(), NOTHING);

    remote.open(Screen::Menu);
    remote.app.ui.tap(x, y * 0.15);
    assert_eq!(remote.felt(), if_fitted(CLICK), "the back arrow");
    remote.app.assert_screen(Screen::Stats);
}

#[test]
fn the_button_clicks_once_and_the_stick_ticks() {
    use InputAction::*;
    let _g = fake::start();
    let mut remote = Remote::new();
    remote.open(Screen::Menu);
    assert_eq!(remote.stick(StickDown), NOTHING, "only shows the focus");
    assert_eq!(remote.stick(StickDown), if_fitted(TICK));
    assert_eq!(remote.stick(StickUp), if_fitted(TICK));
    assert_eq!(remote.stick(StickUp), if_fitted(TICK), "the back button");
    assert_eq!(remote.stick(StickUp), NOTHING, "the end of the list");
    // The press opens the stats page, and that must not add a second click.
    if settings_snapshot().pins.btn1_gpio >= 0 {
        assert_eq!(remote.press(), if_fitted(CLICK));
        remote.app.assert_screen(Screen::Stats);
    }
    // There the stick rides.
    assert_eq!(remote.stick(StickDown), NOTHING);
}

#[test]
fn off_silences_all_but_alerts() {
    use InputAction::*;
    let _g = fake::start();
    let mut remote = Remote::new();
    remote.open(Screen::Settings);
    let state = remote.app.ui.window().as_weak();
    let state = || state.upgrade().unwrap();
    assert_eq!(state().global::<UiState>().get_haptics_supported(), HAPTIC_ENABLED);
    if !HAPTIC_ENABLED {
        haptic_alert(HapticFeedbackPattern::Alert750ms);
        return assert_eq!(remote.felt(), NOTHING);
    }
    let shown = || state().global::<UiState>().get_haptics();
    remote.stick(StickDown);
    assert_eq!(remote.stick(StickDown), TICK, "the page dots");
    for _ in 0..8 + pm_board::EXTRA_BUTTONS.iter().flatten().count() {
        assert_eq!(remote.stick(StickRight), TICK);
    }
    assert_eq!(remote.stick(StickUp), TICK, "the switch");
    let toggle = |remote: &mut Remote| {
        ui_dispatch_activate();
        remote.felt()
    };
    assert!(shown());
    assert_eq!(toggle(&mut remote), NOTHING);
    assert!(!shown() && settings_get_device().haptics == Haptics::Off, "applies before it is saved");

    assert_eq!(remote.stick(StickUp), NOTHING);
    assert_eq!(remote.stick(StickDown), NOTHING);
    haptic_vibrate(HapticFeedbackPattern::DoubleClick);
    assert_eq!(remote.felt(), NOTHING);
    haptic_alert(HapticFeedbackPattern::Alert750ms);
    assert_eq!(remote.felt(), [15]);
    remote.app.ui.advance_ms(400);

    assert_eq!(toggle(&mut remote), CLICK, "On shows itself");
    assert!(shown());
    if settings_snapshot().pins.btn1_gpio >= 0 {
        assert_eq!(remote.press(), CLICK, "the press itself, still with On");
        assert_eq!(remote.press(), CLICK, "only the confirmation");
    }
    toggle(&mut remote);
    remote.app.state().invoke_settings_save();
    remote.app.operate("Saving settings...").unwrap();
    let stored = fake::nvs::dump();
    let haptics = stored.iter().find(|((_, key), _)| key == "haptics").map(|(_, value)| value.clone());
    assert_eq!(haptics, Some(NvsValue::U32(0)));
    assert_eq!(remote.stick(StickDown), NOTHING);
}
