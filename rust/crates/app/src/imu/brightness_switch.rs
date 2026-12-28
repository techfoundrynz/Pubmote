#[derive(Clone, Copy, Default, Debug)]
pub struct BrightnessSwitch { pub changed_ms: u64, pub initialized: bool }
impl BrightnessSwitch {
    pub fn reset(&mut self) { todo!() }
    pub fn should_change(&mut self, _current: u16, _requested: u16, _now_ms: u64) -> bool { todo!() }
}
