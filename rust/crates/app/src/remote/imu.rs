use pm_hal::EspResult;
c_enum! { pub enum ImuGesture { Lowered = 0, Raised = 1, DoubleTap = 2, Moved = 3, } }
pub type ImuGestureCb = fn(ImuGesture);
pub fn imu_init() { todo!() }
pub fn imu_deinit() { todo!() }
pub fn imu_register_gesture_callback(_cb: ImuGestureCb) -> EspResult { todo!() }
pub fn imu_unregister_gesture_callback(_cb: ImuGestureCb) -> EspResult { todo!() }
