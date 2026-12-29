const BRIGHTNESS_SWITCH_DEBOUNCE_MS: u64 = 500;

#[derive(Clone, Copy, Default, Debug)]
pub struct BrightnessSwitch {
    pub changed_ms: u64,
    pub initialized: bool,
}
impl BrightnessSwitch {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// Accepts the first change immediately, then ignores bouncing requests for 500 ms.
    /// The caller supplies the actual display state and retries the latest request.
    pub fn should_change(&mut self, current: u16, requested: u16, now_ms: u64) -> bool {
        if current == requested {
            return false;
        }
        if self.initialized && now_ms.wrapping_sub(self.changed_ms) < BRIGHTNESS_SWITCH_DEBOUNCE_MS {
            return false;
        }
        self.initialized = true;
        self.changed_ms = now_ms;
        true
    }
}
