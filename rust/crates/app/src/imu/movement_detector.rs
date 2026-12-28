#[derive(Clone, Copy, Default, Debug)]
pub struct MovementDetector {
    pub baseline_x: f32, pub baseline_y: f32, pub baseline_z: f32, pub last_sample_ms: u64,
    pub movement_since_ms: u64, pub last_event_ms: u64, pub initialized: bool, pub moving: bool, pub emitted: bool,
}
impl MovementDetector {
    pub fn reset(&mut self) { todo!() }
    pub fn update(&mut self, _now_ms: u64, _ax: f32, _ay: f32, _az: f32, _valid: bool) -> bool { todo!() }
}
