use super::{
    movement_detector::MovementDetector,
    raise_detector::RaiseDetector,
    types::{ImuData, ImuEvent},
};

c_enum! { pub enum ImuGesture { Lowered = 0, Raised = 1, DoubleTap = 2, Moved = 3, } }

/// The detectors behind the gestures.
#[derive(Default)]
pub struct Gestures {
    raise: RaiseDetector,
    movement: MovementDetector,
}
impl Gestures {
    /// The gestures of one sample, in this order: a tap, a movement, and always the pose.
    pub fn update(&mut self, data: &ImuData, now_ms: u64) -> impl Iterator<Item = ImuGesture> + use<> {
        let (x, y, z) = (data.accel_x, data.accel_y, data.accel_z);
        let tap = (data.event == ImuEvent::DoubleTap).then_some(ImuGesture::DoubleTap);
        let moved = self.movement.update(now_ms, x, y, z, data.accel_valid).then_some(ImuGesture::Moved);
        let raised = self.raise.update(now_ms, x, y, z, data.accel_valid);
        let pose = if raised { ImuGesture::Raised } else { ImuGesture::Lowered };
        [tap, moved, Some(pose)].into_iter().flatten()
    }
}
