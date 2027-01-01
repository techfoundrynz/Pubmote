//! What the remote reads from its motion sensor.
pub mod brightness_switch;
pub mod gestures;
pub mod level;
pub mod movement_detector;
pub mod raise_detector;
pub mod types;

use libm::fmaf;

/// `x * x + y * y + z * z` with fused operations, which round once each. The detectors compare such sums with a
/// limit and the golden test compares the bits of their state, so keep the order.
fn squared_length(x: f32, y: f32, z: f32) -> f32 {
    fmaf(z, z, fmaf(x, x, y * y))
}
/// Moves `state` by `alpha` towards the sample that is `delta` away, also with one rounding.
fn low_pass(state: &mut f32, alpha: f32, delta: f32) {
    *state = fmaf(alpha, delta, *state);
}
