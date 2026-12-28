use super::{low_pass, squared_length};

/// Debounced movement events from the accelerometer, independent of the pose.
#[derive(Clone, Copy, Default, Debug)]
pub struct MovementDetector {
    pub baseline_x: f32,
    pub baseline_y: f32,
    pub baseline_z: f32,
    pub last_sample_ms: u64,
    pub movement_since_ms: u64,
    pub last_event_ms: u64,
    pub initialized: bool,
    pub moving: bool,
    pub emitted: bool,
}
impl MovementDetector {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// Acceleration is in g. Returns true for a movement event.
    pub fn update(&mut self, now_ms: u64, ax: f32, ay: f32, az: f32, valid: bool) -> bool {
        if !valid || !ax.is_finite() || !ay.is_finite() || !az.is_finite() {
            self.moving = false;
            return false;
        }
        let since_last = now_ms.wrapping_sub(self.last_sample_ms);
        if !self.initialized || since_last > 250 {
            self.baseline_x = ax;
            self.baseline_y = ay;
            self.baseline_z = az;
            self.initialized = true;
            self.moving = false;
            self.last_sample_ms = now_ms;
            return false;
        }
        let dx = ax - self.baseline_x;
        let dy = ay - self.baseline_y;
        let dz = az - self.baseline_z;
        let dt = since_last as f32;
        let alpha = dt / (300.0 + dt);
        low_pass(&mut self.baseline_x, alpha, dx);
        low_pass(&mut self.baseline_y, alpha, dy);
        low_pass(&mut self.baseline_z, alpha, dz);
        self.last_sample_ms = now_ms;

        // Require >0.2 g change across at least two normal 50 ms samples. A resting
        // orientation, sensor noise, or a single isolated spike must not wake the UI.
        if squared_length(dx, dy, dz) < 0.2 * 0.2 {
            self.moving = false;
            return false;
        }
        if !self.moving {
            self.moving = true;
            self.movement_since_ms = now_ms;
            return false;
        }
        if now_ms.wrapping_sub(self.movement_since_ms) < 40
            || (self.emitted && now_ms.wrapping_sub(self.last_event_ms) < 750)
        {
            return false;
        }
        self.emitted = true;
        self.last_event_ms = now_ms;
        true
    }
}
