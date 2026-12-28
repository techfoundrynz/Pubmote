//! The button logic of Espressif's `iot_button` 4.2.1 (`button_handler`), for the events we use.

/// `CONFIG_BUTTON_PERIOD_TIME_MS`: call [`Button::tick`] this often.
pub const TICK_MS: u32 = 5;
pub const SHORT_PRESS_MS: u32 = 180;
pub const LONG_PRESS_MS: u32 = 1000;
const DEBOUNCE_TICKS: u8 = 2;
const SHORT_TICKS: u32 = SHORT_PRESS_MS / TICK_MS;
const LONG_TICKS: u32 = LONG_PRESS_MS / TICK_MS;
/// Hold events repeat every 20 ms.
const HOLD_TICKS: u32 = 20 / TICK_MS;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    PressDown,
    PressUp,
    SingleClick,
    DoubleClick,
    /// Sent again and again while a long press goes on.
    LongPressHold,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum State {
    #[default]
    Idle,
    Pressed,
    /// Up again, and waiting whether another press follows.
    Released,
    PressedAgain,
    LongPressed,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Button {
    state: State,
    /// Ticks since the last change of `state`, with the exceptions of the C code.
    ticks: u32,
    /// The debounced level.
    pressed: bool,
    debounce: u8,
    /// Presses in this group of clicks.
    presses: u8,
    holds: u32,
}
impl Button {
    pub const fn new() -> Self {
        Button { state: State::Idle, ticks: 0, pressed: false, debounce: 0, presses: 0, holds: 0 }
    }
    /// `raw` is true while the pin has its active level.
    pub fn tick(&mut self, raw: bool) -> Option<Event> {
        if self.state != State::Idle {
            self.ticks = self.ticks.wrapping_add(1);
        }
        if raw == self.pressed {
            self.debounce = 0;
        } else {
            self.debounce += 1;
            if self.debounce >= DEBOUNCE_TICKS {
                self.pressed = raw;
                self.debounce = 0;
            }
        }
        match self.state {
            State::Idle if self.pressed => {
                self.ticks = 0;
                self.presses = 1;
                self.state = State::Pressed;
                Some(Event::PressDown)
            }
            State::Idle => None,
            State::Pressed if !self.pressed => {
                self.ticks = 0;
                self.state = State::Released;
                Some(Event::PressUp)
            }
            State::Pressed => {
                if self.ticks >= LONG_TICKS {
                    self.state = State::LongPressed;
                }
                None
            }
            State::Released if self.pressed => {
                self.presses = self.presses.wrapping_add(1);
                self.ticks = 0;
                self.state = State::PressedAgain;
                Some(Event::PressDown)
            }
            State::Released if self.ticks > SHORT_TICKS => {
                self.state = State::Idle;
                match self.presses {
                    1 => Some(Event::SingleClick),
                    2 => Some(Event::DoubleClick),
                    _ => None,
                }
            }
            State::Released => None,
            // A later press never becomes a long press.
            State::PressedAgain if self.pressed => None,
            State::PressedAgain => {
                if self.ticks < SHORT_TICKS {
                    self.ticks = 0;
                    self.state = State::Released;
                } else {
                    self.state = State::Idle;
                }
                Some(Event::PressUp)
            }
            State::LongPressed if !self.pressed => {
                self.state = State::Idle;
                self.holds = 0;
                Some(Event::PressUp)
            }
            State::LongPressed => {
                let due = (self.holds.wrapping_add(1)).wrapping_mul(HOLD_TICKS).wrapping_add(LONG_TICKS);
                (self.ticks >= due).then(|| {
                    self.holds += 1;
                    Event::LongPressHold
                })
            }
        }
    }
}
