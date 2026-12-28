use pm_hal::EspResult;
pub fn acc1_power_set_level(_enable: bool) { todo!() }
pub fn acc2_power_set_level(_level: u8) { todo!() }
pub fn power_management_preinit() { todo!() }
/// May go straight back to sleep before the charger or accessories start.
pub fn power_management_check_early_wake() { todo!() }
pub fn power_management_init() { todo!() }
pub fn power_management_is_power_connected() -> bool { todo!() }
pub fn power_management_woke_for_charging() -> bool { todo!() }
pub fn enter_sleep() { todo!() }
pub fn power_management_enter_shipping_mode() -> EspResult { todo!() }
pub fn power_management_take_shipping_error() -> bool { todo!() }
