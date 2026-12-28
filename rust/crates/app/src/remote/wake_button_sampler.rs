use pm_hal::EspResult;
c_enum! { pub enum WakeButtonSample { Unavailable = 0, Pending = 1, Confirmed = 2, Cancelled = 3, } }
/// Load before sleep; the coprocessor stays stopped until a button wake.
pub fn wake_button_sampler_prepare(_gpio: i32, _active_level: i32) -> EspResult { todo!() }
/// Keeps RTC input ownership until sampling finishes, before digital GPIO init.
pub fn wake_button_sampler_finish() { todo!() }
pub fn wake_button_sampler_result() -> WakeButtonSample { todo!() }
