//! Memory report for `pm_board::DEBUG_MEMORY` builds.
use core::ffi::CStr;
use embassy_time::{Duration, Ticker};
use pm_hal::{
    Exec, Pool,
    heap::{free_size, largest_block, minimum_free, psram_atomics_work, small_blocks_in_psram},
    logi, logw, poll_time, task,
};

const TAG: &CStr = c"PUBREMOTE-MEM";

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

/// Free and lowest internal heap plus the stack headroom of each executor.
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
    for (task, us) in poll_time::longest() {
        logi!(TAG, "longest poll of {task}: {us} us");
    }
    for exec in Exec::ALL {
        if let Some(thread) = task::find(exec.name()) {
            logw!(TAG, "stack {:<18} unused={:5}", exec.name().to_str().unwrap_or(""), thread.stack_high_water());
        }
    }
}
/// Reports every 2 s for good.
pub async fn mem_debug_task() {
    let mut ticker = Ticker::every(Duration::from_secs(2));
    loop {
        ticker.next().await;
        mem_debug_report();
    }
}
