//! Memory report for `pm_board::DEBUG_MEMORY` builds.
use core::ffi::CStr;
use pm_hal::{
    Pool,
    heap::{free_size, largest_block, minimum_free, psram_atomics_work, small_blocks_in_psram},
    logi, logw, task,
};

const TAG: &CStr = c"PUBREMOTE-MEM";

const WATCHED_TASKS: [&CStr; 13] = [
    c"slint_event_loop",
    c"slint_input_task",
    c"imu_task",
    c"monitor_task",
    c"receiver_task",
    c"transmitter_task",
    c"connection_task",
    c"power_management_task",
    c"led_task",
    c"buzzer_task",
    c"ble_rssi_poll",
    c"thumbstick_task",
    c"orchestrator",
];

/// Internal RAM is the scarce pool: the largest free block is what Bluetooth and
/// the panel buffers actually run out of.
pub fn mem_mark(label: &str) {
    if pm_board::DEBUG_MEMORY {
        logw!(
            TAG,
            "mem {label:<18} internal={:6} largest={:6} psram={:8}",
            free_size(Pool::Internal),
            largest_block(Pool::Internal),
            free_size(Pool::Psram)
        );
    }
}

/// Free and lowest internal heap plus the stack headroom of each task.
pub fn mem_debug_report() {
    if !pm_board::DEBUG_MEMORY {
        return;
    }
    logi!(
        TAG,
        "internal free={} min-ever={} largest={} psram={}",
        free_size(Pool::Internal),
        minimum_free(Pool::Internal),
        largest_block(Pool::Internal),
        free_size(Pool::Psram)
    );
    // Not in the C++ firmware.
    logi!(TAG, "small blocks in PSRAM={} PSRAM atomics={:?}", small_blocks_in_psram(), psram_atomics_work());
    for name in WATCHED_TASKS {
        if let Some(handle) = task::find(name) {
            // The names are cut to 15 characters, as FreeRTOS does.
            let name = name.to_str().unwrap_or("");
            logw!(TAG, "stack {:<18} unused={:5}", &name[..name.len().min(15)], handle.stack_high_water());
        }
    }
}
