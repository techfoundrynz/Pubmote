//! The About page: versions, battery, memory and charger values.
use crate::screens::ui_access::{global, open_screen};
use crate::ui::{screen_status::is_about_screen_active, slint_window::get_slint_window, ui_local::ui_local};
use alloc::{format, rc::Rc, string::String};
use core::{cell::RefCell, ffi::CStr};
use pm_board::*;
use pm_control::{link::link_stats, stats::stats_snapshot};
use pm_core::cformat::{Value, printf};
use pm_core::conversion_utils::convert_c_to_f;
use pm_core::telemetry_types::RemoteChargeState;
use pm_hal::{Pool, heap, system, time};
use pm_services::charge::charge_driver::{ChargeDiagnostics, charge_driver_get_diagnostics, charge_state_to_string};
use pm_settings::{state::settings_get_device, types::TempUnits};
use pm_ui::{
    Screen, StatEntry,
    slint::{Model, ModelRc, VecModel},
};

const TAG: &CStr = c"PUBMOTE-ABOUT_SCREEN";

struct Shown {
    /// The UI retains the outgoing model during its exit animation after our
    /// reference is released.
    model: Rc<VecModel<StatEntry>>,
    has_current: bool,
}
ui_local! { static SHOWN: RefCell<Option<Shown>> = RefCell::new(None); }

const CHARGER_ROWS: usize = 10;
const CHARGER_LABELS: [&str; CHARGER_ROWS] = [
    "USB power",
    "Source",
    "Charge enabled",
    "Mode",
    "Input limit",
    "Input regulation",
    "Fault now",
    "Last fault",
    "Sample age",
    "Temperature",
];

fn format_fault(fault: i16) -> String {
    if fault < 0 {
        return "Read error".into();
    }
    if fault == 0 {
        return "None".into();
    }
    let reason = match fault {
        f if f & 0x80 != 0 => "Watchdog",
        f if f & 0x40 != 0 => "Boost",
        f if f & 0x30 == 0x10 => "Input",
        f if f & 0x30 == 0x20 => "Thermal",
        f if f & 0x30 == 0x30 => "Timer",
        f if f & 0x08 != 0 => "Battery",
        f if f & 0x07 != 0 => "Temperature",
        _ => "Unknown",
    };
    // Keep the complete bitmask even if more than one fault is set.
    format!("{reason} (0x{fault:02X})")
}

fn format_temperature(celsius: i32) -> String {
    match settings_get_device().temp_units {
        TempUnits::Fahrenheit => format!("{:.0} F", convert_c_to_f(celsius as f32)),
        _ => format!("{celsius} C"),
    }
}

/// The values of the charger rows at `now_ms`.
pub fn format_charger_rows(status: &ChargeDiagnostics, now_ms: u32) -> [String; CHARGER_ROWS] {
    if status.sample_ms == 0 {
        return core::array::from_fn(|_| "Reading...".into());
    }
    let mut values: [String; CHARGER_ROWS] = core::array::from_fn(|_| "Read error".into());
    let register = |index: usize| Some(status.registers[index]).filter(|value| *value >= 0);
    let input = register(0x00);
    let config = register(0x03);
    if let Some(power) = register(0x0B) {
        const SOURCES: [&str; 8] =
            ["None", "USB host", "USB CDP", "USB DCP", "High voltage", "Adapter", "Nonstandard", "OTG"];
        values[0] = if power & 0x04 != 0 { "Good" } else { "Not good" }.into();
        values[1] = SOURCES[(power >> 5 & 7) as usize].into();
    }
    if let Some(config) = config {
        values[2] = if config & 0x10 != 0 { "Yes" } else { "No" }.into();
    }
    if let (Some(input), Some(config)) = (input, config) {
        values[3] = if input & 0x80 != 0 {
            "Input off (HIZ)"
        } else if config & 0x20 != 0 {
            "OTG"
        } else {
            "Normal"
        }
        .into();
    }
    if let Some(input) = input {
        values[4] = format!("{} mA", 100 + (input & 0x3F) * 50);
    }
    if let Some(limits) = register(0x13) {
        values[5] = match limits & 0xC0 {
            0xC0 => "Voltage + current",
            0x80 => "Voltage",
            0x40 => "Current",
            _ => "None",
        }
        .into();
    }
    values[6] = format_fault(status.fault_current);
    values[7] = format_fault(status.last_fault);
    values[8] = format!("{} s", now_ms.wrapping_sub(status.sample_ms) / 1000);
    if let Some(celsius) = status.temperature() {
        values[9] = format_temperature(celsius);
    }
    values
}

const LINK_LABELS: [&str; 3] = ["Signal", "Lost packets", "Send time"];
/// The radio link to the board since the remote last connected.
fn format_link_rows(signal: i32) -> [String; 3] {
    let link = link_stats();
    let total = link.delivered + link.lost;
    if total == 0 {
        return core::array::from_fn(|_| "-".into());
    }
    let percent = f64::from(link.lost) * 100.0 / f64::from(total);
    [
        if signal > -255 { format!("{signal} dBm") } else { "-".into() },
        format!("{} ({percent:.1}%)", link.lost),
        format!("{:.1} ms", f64::from(link.send_us) / 1000.0),
    ]
}

fn update_about_version_info() {
    let mut text = format!(
        "Version: {VERSION_MAJOR}.{VERSION_MINOR}.{VERSION_PATCH}.{RELEASE_VARIANT}\nHW: {BOARD}\nHash: {BUILD_ID}"
    );
    text.truncate(127);
    global(|state| state.set_version_info(text.into()));
}

fn row(label: &str, value: &str) -> StatEntry {
    StatEntry { label: label.into(), value: value.into(), is_header: false }
}
fn header(label: &str) -> StatEntry {
    StatEntry { label: label.into(), value: "".into(), is_header: true }
}
fn update_row(model: &VecModel<StatEntry>, index: usize, value: &str) {
    if let Some(mut entry) = model.row_data(index)
        && entry.value != value
    {
        entry.value = value.into();
        model.set_row_data(index, entry);
    }
}

/// Entry and the one-second UI timer both run on the Slint event loop.
pub fn update_about_stats() {
    if get_slint_window().is_none() || !is_about_screen_active() {
        return;
    }
    let telemetry = stats_snapshot();
    let volts = f32::from(telemetry.remote_battery_voltage) / 1000.0;
    let voltage = printf::<16>("%.2f V", Value::Float(volts.into()));
    let level = format!("{}%", telemetry.remote_battery_percentage);
    let current = format!("{} mA", telemetry.charge_current);
    let memory = [
        ("Internal free", heap::free_size(Pool::Internal)),
        ("Min ever", heap::minimum_free(Pool::Internal)),
        ("Largest block", heap::largest_block(Pool::Internal)),
        ("PSRAM free", heap::free_size(Pool::Psram)),
    ];
    let chip_temperature = system::temperature().map_or("-".into(), format_temperature);
    // Changes when the chip gets too warm or too cold for 120 MHz.
    let psram_speed = heap::psram_tuning().map_or("-".into(), |tuning| format!("{} MHz", tuning.mhz));
    let link = format_link_rows(telemetry.signal_strength);
    let charge = charge_state_to_string(telemetry.charge_state);
    let show_current = telemetry.charge_state != RemoteChargeState::NotCharging && telemetry.charge_current > 0;
    let charger = charge_driver_get_diagnostics()
        .map(|status| (status.chip, format_charger_rows(&status, (time::now_us() / 1000) as u32)));

    let new_model = SHOWN.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(shown) = slot.as_mut() else {
            let model = Rc::new(VecModel::default());
            model.push(header("BATTERY"));
            model.push(row("Voltage", &voltage));
            model.push(row("Level", &level));
            model.push(row("State", charge));
            if show_current {
                model.push(row("Current", &current));
            }
            model.push(header("ESP32-S3"));
            for (label, bytes) in memory {
                model.push(row(label, &format!("{bytes}")));
            }
            model.push(row("Temperature", &chip_temperature));
            model.push(row("PSRAM speed", &psram_speed));
            model.push(header("BOARD LINK"));
            for (label, value) in LINK_LABELS.iter().zip(&link) {
                model.push(row(label, value));
            }
            if let Some((chip, values)) = &charger {
                model.push(header(chip));
                for (label, value) in CHARGER_LABELS.iter().zip(values) {
                    model.push(row(label, value));
                }
            }
            *slot = Some(Shown { model: model.clone(), has_current: show_current });
            return Some(model);
        };

        // Preserve the model and row instances; only charge-current visibility changes
        // the list structure. Memory counters can change on every refresh.
        let model = &shown.model;
        if show_current && !shown.has_current {
            model.insert(4, row("Current", &current));
        } else if !show_current && shown.has_current {
            model.remove(4);
        }
        shown.has_current = show_current;
        update_row(model, 1, &voltage);
        update_row(model, 2, &level);
        update_row(model, 3, charge);
        if show_current {
            update_row(model, 4, &current);
        }
        let memory_start = if show_current { 6 } else { 5 };
        for (i, (_, bytes)) in memory.iter().enumerate() {
            update_row(model, memory_start + i, &format!("{bytes}"));
        }
        update_row(model, memory_start + 4, &chip_temperature);
        update_row(model, memory_start + 5, &psram_speed);
        for (i, value) in link.iter().enumerate() {
            update_row(model, memory_start + 7 + i, value);
        }
        if let Some((_, values)) = &charger {
            for (i, value) in values.iter().enumerate() {
                update_row(model, memory_start + 11 + i, value);
            }
        }
        None
    });
    if let Some(model) = new_model {
        global(|state| state.set_about_stats(ModelRc::from(model)));
    }
}

pub fn setup_about_properties() {
    update_about_version_info();
    update_about_stats();
}

pub fn teardown_about_properties() {
    SHOWN.with(|shown| shown.take());
}

pub fn handle_about_back() {
    pm_hal::logi!(TAG, "About back pressed");
    open_screen(Screen::Menu);
}

pub fn handle_about_check_updates() {
    pm_hal::logi!(TAG, "Check updates pressed");
    open_screen(Screen::Update);
}
