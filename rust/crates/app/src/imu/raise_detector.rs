#[derive(Clone, Copy, Default, Debug)]
pub struct RaiseDetector {
    pub gravity_x: f32, pub gravity_y: f32, pub gravity_z: f32, pub last_sample_ms: u64, pub raised_ms: u64,
    pub armed_ms: u64, pub initialized: bool, pub raised: bool, pub armed: bool,
}
impl RaiseDetector {
    pub fn reset(&mut self) { todo!() }
    pub fn update(&mut self, _now_ms: u64, _ax: f32, _ay: f32, _az: f32, _valid: bool) -> bool { todo!() }
}
