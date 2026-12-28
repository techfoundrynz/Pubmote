c_enum! { pub enum UtilizationStatus { None = 0, Caution = 1, Warning = 2, Critical = 3, } }
pub fn get_utilization_status(_utilization: u8) -> UtilizationStatus { todo!() }
pub fn get_utilization_color(_status: UtilizationStatus) -> u32 { todo!() }
pub fn vehicle_monitor_init() { todo!() }
pub fn vehicle_monitor_deinit() { todo!() }
