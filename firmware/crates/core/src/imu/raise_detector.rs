use super::{low_pass, squared_length};

// Starting values to tune with recorded pickup, reading and riding traces.
const FILTER_MS: f32 = 150.0;
const ENTER_Z: f32 = 0.75;
const EXIT_Z: f32 = 0.55;
const PICKUP_RESIDUAL_G: f32 = 0.12;
const MIN_ACCEL_G: f32 = 0.8;
const MAX_ACCEL_G: f32 = 1.2;
const MAX_RAISED_MS: u64 = 15000;
const ARM_MS: u64 = 2500;
const SAMPLE_GAP_MS: u64 = 250;
const INVALID_MS: u64 = 500;

/// Accelerometer-only raise-to-view state. Times are monotonic milliseconds.
#[derive(Clone, Copy, Default, Debug)]
pub struct RaiseDetector {
    pub gravity_x: f32,
    pub gravity_y: f32,
    pub gravity_z: f32,
    pub last_sample_ms: u64,
    pub raised_ms: u64,
    pub armed_ms: u64,
    pub initialized: bool,
    pub raised: bool,
    pub armed: bool,
}
impl RaiseDetector {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    fn set_lowered(&mut self) -> bool {
        if self.raised {
            self.raised = false;
            self.armed = false;
        }
        self.raised
    }
    pub fn update(&mut self, now_ms: u64, ax: f32, ay: f32, az: f32, valid: bool) -> bool {
        if self.raised && now_ms.wrapping_sub(self.raised_ms) >= MAX_RAISED_MS {
            return self.set_lowered();
        }
        let magnitude = libm::sqrtf(squared_length(ax, ay, az));
        let since_last = now_ms.wrapping_sub(self.last_sample_ms);
        // A NaN is in no range, so it is invalid too.
        if !valid || !(MIN_ACCEL_G..=MAX_ACCEL_G).contains(&magnitude) {
            // Missing/implausible samples cannot establish a pose or a pickup.
            self.armed = false;
            if self.initialized && since_last >= INVALID_MS {
                return self.set_lowered();
            }
            return self.raised;
        }

        let fresh = !self.initialized || since_last > SAMPLE_GAP_MS;
        let mut residual = 0.0;
        if fresh {
            self.gravity_x = ax;
            self.gravity_y = ay;
            self.gravity_z = az;
            self.armed = false;
            self.initialized = true;
        } else {
            let dx = ax - self.gravity_x;
            let dy = ay - self.gravity_y;
            let dz = az - self.gravity_z;
            residual = libm::sqrtf(squared_length(dx, dy, dz));
            let dt = since_last as f32;
            let alpha = dt / (FILTER_MS + dt);
            low_pass(&mut self.gravity_x, alpha, dx);
            low_pass(&mut self.gravity_y, alpha, dy);
            low_pass(&mut self.gravity_z, alpha, dz);
        }
        self.last_sample_ms = now_ms;
        // Pose transitions are immediate. Bounce suppression belongs to the HBM
        // switch, rather than adding a dwell requirement to the pose detector.
        // The gravity filter above is used only to recognize pickup motion.
        let z = az / magnitude;

        if !self.raised {
            // A static face-up remote at startup must not enable HBM. Allow a lowered
            // pose or pickup motion, including a pickup that retains its orientation.
            if z < EXIT_Z || (!fresh && residual > PICKUP_RESIDUAL_G) {
                self.armed = true;
                self.armed_ms = now_ms;
            }
            if self.armed && now_ms.wrapping_sub(self.armed_ms) > ARM_MS {
                self.armed = false;
            }
        }
        if self.raised {
            if z < EXIT_Z {
                return self.set_lowered();
            }
        } else if self.armed && z > ENTER_Z {
            self.raised = true;
            self.raised_ms = now_ms;
            self.armed = false;
        }
        self.raised
    }
}
