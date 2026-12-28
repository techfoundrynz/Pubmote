//! When the charge page opens, blanks and powers the remote off.
//! Pure state, UI task only. Port of `charge_screen_state.h`.

/// Blanking is distinct from dismissing the charge page.
#[derive(Clone, Copy, Default, Debug)]
pub struct ChargeScreenIdleState {
    active: bool,
    blanked: bool,
    visible_since: u64,
}
impl ChargeScreenIdleState {
    pub const fn new() -> Self {
        ChargeScreenIdleState { active: false, blanked: false, visible_since: 0 }
    }
    pub fn enter(&mut self, now_ms: u64) {
        *self = ChargeScreenIdleState { active: true, blanked: false, visible_since: now_ms };
    }
    pub fn exit(&mut self) {
        self.active = false;
        self.blanked = false;
    }
    /// True once, when the page has been visible for 30 seconds.
    pub fn update(&mut self, now_ms: u64) -> bool {
        if !self.active || self.blanked || now_ms.wrapping_sub(self.visible_since) < 30000 {
            return false;
        }
        self.blanked = true;
        true
    }
    pub fn wake(&mut self, now_ms: u64) -> bool {
        if !self.active || !self.blanked {
            return false;
        }
        self.blanked = false;
        self.visible_since = now_ms;
        true
    }
    pub fn is_blanked(&self) -> bool {
        self.active && self.blanked
    }
    pub fn wake_for_event(&mut self, now_ms: u64, event_ms: u64) -> bool {
        // Worker events can wait in the UI queue across a timeout or another wake.
        event_ms >= self.visible_since + 30000 && self.wake(now_ms)
    }
}

/// One presentation per connection; dismissal lasts until unplugging.
#[derive(Clone, Copy, Debug)]
pub struct ChargeScreenState {
    connected: bool,
    pending: bool,
    initialized: bool,
    power_off_on_unplug: bool,
}
impl ChargeScreenState {
    pub const fn new(charger_wake: bool) -> Self {
        ChargeScreenState { connected: false, pending: false, initialized: false, power_off_on_unplug: charger_wake }
    }
    pub fn update(&mut self, powered: bool) {
        if !self.initialized {
            // USB already present during reset/button wake is the boot baseline,
            // not a new connection. Only a charger wake should open the screen.
            self.initialized = true;
            self.connected = powered;
            self.pending = powered && self.power_off_on_unplug;
            return;
        }
        if !powered {
            self.pending = false;
        } else if !self.connected {
            self.pending = true;
        }
        self.connected = powered;
    }
    pub fn should_show(&self, board_control_active: bool, boot_complete: bool) -> bool {
        self.pending && !board_control_active && boot_complete
    }
    pub fn should_power_off(&self) -> bool {
        self.power_off_on_unplug && !self.connected
    }
    pub fn presented(&mut self) {
        self.pending = false;
    }
    pub fn dismiss(&mut self) {
        self.pending = false;
        self.power_off_on_unplug = false;
    }
}
