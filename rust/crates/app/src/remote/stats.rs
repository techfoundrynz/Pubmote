use super::settings::{get_default_device_index, get_paired_device};
use crate::modules::stats::{VehicleType, stats_reset, stats_update};

/// Boot and disconnect policy: resets board data to the selected vehicle.
pub fn stats_init() {
    let device = u8::try_from(get_default_device_index()).ok().and_then(get_paired_device);
    stats_reset(device.map_or(VehicleType::Unspecified as u8, |d| d.vehicle_type));
    stats_update();
}
