c_enum! { pub enum ImuEvent { None = 0, WomMotion = 1, Tap = 2, DoubleTap = 3, OrientationChange = 4, } }
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ImuData {
    pub accel_x: f32, pub accel_y: f32, pub accel_z: f32, pub gyro_x: f32, pub gyro_y: f32, pub gyro_z: f32,
    pub event: ImuEvent, pub accel_valid: bool, pub gyro_valid: bool,
}
