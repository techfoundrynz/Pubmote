//! Runs the scripts in `tests/golden/settings/scripts.txt` and compares every answer with the recording from the
//! C++ firmware 0.12.1: result, log lines, settings in RAM and all bytes of the NVS partition. The scripts contain
//! values of other firmware versions, full partitions and power losses.
use pm_control::boards::*;
use pm_hal::{EspErr, EspResult, NvsValue, fake, nvs};
use pm_services::radio_session::settings_replace_pairing;
use pm_settings::{input_state::*, records::*, state::*, store::nvs_write_blob, types::*};
use std::sync::LazyLock;

fn crc32(data: &[u8]) -> u32 {
    static TABLE: LazyLock<[u32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| (c >> 1) ^ if c & 1 != 0 { 0xEDB8_8320 } else { 0 }))
    });
    !data.iter().fold(!0, |crc, b| TABLE[(crc as u8 ^ b) as usize] ^ (crc >> 8))
}
fn pattern(len: usize, mut seed: u32, text: bool) -> Vec<u8> {
    let mut next = || {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        seed >> 16
    };
    (0..len).map(|_| if text { b'a' + (next() % 26) as u8 } else { next() as u8 }).collect()
}
fn stored_value(kind: &str, text: &str, seed: u32) -> NvsValue {
    match kind {
        "u8" => NvsValue::U8(text.parse().unwrap()),
        "u32" => NvsValue::U32(text.parse().unwrap()),
        "i32" => NvsValue::I32(text.parse().unwrap()),
        "str" => NvsValue::Str(String::from_utf8(pattern(text.parse().unwrap(), seed, true)).unwrap()),
        "blob" => NvsValue::Blob(pattern(text.parse().unwrap(), seed, false)),
        other => panic!("{other}"),
    }
}

fn state_text() -> String {
    let s = settings_snapshot();
    let d = s.device;
    let list = |numbers: &[i64]| numbers.iter().map(|n| format!("{n},")).collect::<String>();
    let mac = |mac: &Mac| mac.iter().map(|b| format!("{b:02x}")).collect::<String>() + ",";
    let float = |v: f32| format!("{:08x}", v.to_bits());
    let device = list(&[
        d.bl_level as i64,
        d.screen_rotation as i64,
        d.auto_off_time as i64,
        d.temp_units as i64,
        d.distance_units as i64,
        d.startup_sound as i64,
        d.theme_color as i64,
        d.battery_display as i64,
        d.secondary_stat_display as i64,
        d.pocket_mode as i64,
        d.double_press_action as i64,
        d.dimming_mode as i64,
        d.led_mode as i64,
    ]);
    let p = s.pins;
    let pins = list(&[p.js_x_gpio as i64, p.js_y_gpio as i64, p.btn1_gpio as i64, p.btn1_active_level as i64]);
    let c = s.calibration;
    let words = [c.x_min, c.x_max, c.y_min, c.y_max, c.x_center, c.y_center, c.deadband];
    let calibration = list(&words.map(i64::from)) + &list(&[c.invert_y as i64, c.invert_x as i64]) + &float(c.expo);
    let i = s.imu;
    let imu = float(i.accel_x_offset)
        + &float(i.accel_y_offset)
        + &float(i.accel_z_offset)
        + &list(&[i.invert_x as i64, i.invert_y as i64, i.invert_z as i64, i.swap_xy as i64]);
    let p = s.pairing;
    let mut pairing = list(&[p.secret_code as i64])
        + &mac(&p.remote_addr)
        + &list(&[p.channel as i64, p.device_count as i64, p.default_index as i64]);
    for e in p.devices {
        pairing += &(mac(&e.mac) + &list(&[e.channel as i64, e.secret_code as i64, e.vehicle_type as i64]));
    }
    format!("{device}/{pins}/{calibration}/{imu}/{pairing}")
}
/// The log lines of the settings modules since the last call, without the time.
fn logs() -> String {
    let mut text = String::new();
    for line in fake::log::lines() {
        let Some(at) = line.find("PUBMOTE-SETTINGS") else { continue };
        let level = line.chars().find(|c| "EWIDV".contains(*c)).unwrap();
        // The recording has the old name.
        let line = line[at..].trim_end_matches('\n').replace("PUBMOTE", "PUBREMOTE");
        // No radio session runs here.
        if !line.contains("Failed to reconnect") {
            text += &format!("{level} {line}\n");
        }
    }
    fake::log::reset();
    text
}

fn device(i: u32) -> PairedDevice {
    PairedDevice {
        mac: [i as u8; 6],
        channel: (i * 37) as u8,
        secret_code: i.wrapping_mul(0x0102_0304),
        vehicle_type: (i % 5) as u8,
    }
}
fn init() -> EspResult {
    settings_init(&SettingsChecks {
        dimming_mode_supported: |_| true,
        hbm_mode_supported: |mode| mode == HbmMode::Off,
        validate_pins: |pins| {
            let twice = pins.js_x_gpio >= 0 && pins.js_x_gpio == pins.js_y_gpio;
            if twice { Err(format!("Pin {} used twice", pins.js_x_gpio)) } else { Ok(()) }
        },
    });
    Ok(())
}
fn zero_state() {
    settings_state_init(&SettingsSnapshot::ZERO);
}
/// Runs an `s_` command. `None`: the result only shows in the log, because the save is a job of `Worker`.
fn run(word: &[&str]) -> (Option<EspResult>, String) {
    let number = |i: usize| word[i].parse::<f64>().unwrap();
    let integer = |i: usize| number(i) as i64;
    let flag = |i: usize| number(i) != 0.0;
    let mut out = String::from("-");
    let mut result = Some(Ok(()));
    let yes = |b: bool| (b as u8).to_string();
    match word[0] {
        "s_init" => result = Some(init()),
        "s_restart" => {
            zero_state();
            fake::nvs::restart();
            result = Some(init());
        }
        "s_ssid" => out = get_wifi_ssid(),
        "s_password" => out = get_wifi_password(),
        "s_pair" => {
            let d = device(integer(1) as u32);
            settings_set_peer(&d.mac, d.channel);
            settings_set_pairing_secret(d.secret_code);
            save_pairing_data();
            result = None;
        }
        "s_store" => {
            let mut blob = Vec::new();
            for d in (0..5).map(|i| device(integer(1) as u32 + i)) {
                blob.extend_from_slice(&d.mac);
                blob.extend_from_slice(&[d.channel, 0]);
                blob.extend_from_slice(&d.secret_code.to_le_bytes());
                blob.extend_from_slice(&[d.vehicle_type, 0, 0, 0]);
            }
            result = Some(nvs_write_blob("paired_devices", &blob));
        }
        "s_active" => out = yes(set_active_paired_device(integer(1) as u8)),
        "s_delete" => out = yes(delete_paired_device_index(integer(1) as u8)),
        "s_replace" => {
            let devices: Vec<_> = (0..integer(2) as u32).map(|i| device(integer(1) as u32 + i)).collect();
            result = Some(settings_replace_pairing(&devices, integer(3) as i8));
        }
        "s_secret" => out = yes(set_current_default_device_secret(integer(1) as u32)),
        "s_mode" => {
            out = format!(
                "{}{}",
                settings_get_board_comms_mode(integer(1) as i8) as i32,
                settings_get_active_comms_mode() as i32
            )
        }
        "s_paired" => out = yes(is_paired_mac(&device(integer(1) as u32).mac)),
        "s_calibrate" => {
            let mut c = settings_get_calibration();
            (c.x_min, c.x_max) = (integer(1) as u16, integer(2) as u16);
            (c.y_center, c.deadband) = (integer(3) as u16, integer(4) as u16);
            (c.expo, c.invert_x, c.invert_y) = (number(5) as f32, flag(6), flag(7));
            out = yes(settings_set_calibration(&c));
            result = Some(save_input_calibration());
        }
        "s_pins" => {
            let pins = InputPinSettings {
                js_x_gpio: integer(1) as i8,
                js_y_gpio: integer(2) as i8,
                btn1_gpio: integer(3) as i8,
                btn1_active_level: integer(4) as u8,
            };
            let calibration = settings_get_calibration();
            out = yes(settings_calibration_needed(&pins, &calibration));
            result = Some(settings_store_input_state(&pins, &calibration));
            settings_publish_input(&pins, &calibration);
        }
        "s_reset_axis" => reset_axis_calibration(flag(1), flag(2)),
        "s_imu" => settings_apply_imu_calibration(&ImuCalibrationSettings {
            accel_x_offset: number(1) as f32,
            accel_y_offset: number(2) as f32,
            accel_z_offset: number(3) as f32,
            invert_x: flag(4),
            invert_y: flag(5),
            invert_z: flag(6),
            swap_xy: flag(7),
        }),
        "s_auto_off" => out = format!("{},{}", get_auto_off_ms(), is_pocket_mode_enabled() as u8),
        other => panic!("unknown command {other}"),
    }
    fake::exec::block_on(settings_flush());
    (result, if out.is_empty() { "''".into() } else { out })
}

#[test]
fn same_records_logs_and_flash_as_in_the_recording() {
    if pm_board::BOARD != "pingumote_esp32s3_touch_amoled_132" {
        return println!("Skipped: the recording has the pins of Pingumote");
    }
    let _g = fake::start();
    let path = std::env::var("SETTINGS_SCRIPTS").unwrap_or("../../tests/golden/settings/scripts.txt".into());
    let scripts = std::fs::read_to_string(path).unwrap();
    let mut history: Vec<&str> = Vec::new();
    let mut state = "";
    for line in scripts.lines() {
        let (command, expected) = line.split_once(" => ").unwrap();
        let word: Vec<&str> = command.split_whitespace().collect();
        if command == "blank" {
            history.clear();
        }
        history.push(command);
        let context = || format!("after {}", history.join("\n"));
        let flash = |expected: &str| {
            assert_eq!(format!("{:08x}", crc32(&fake::nvs::image())), expected, "flash {}", context());
        };
        match word[0] {
            "blank" => {
                fake::nvs::load_image(&[0xff; 0x5000]).unwrap();
                fake::nvs::restart();
                flash(expected);
            }
            "init" => {
                nvs::init().unwrap();
                flash(expected);
            }
            "cut" => fake::nvs::cut_power(word[1].parse().unwrap(), word[2].parse().unwrap()),
            "set" => {
                let _ = nvs::set(word[1], word[2], &stored_value(word[3], word[4], word[5].parse().unwrap()));
                flash(expected);
            }
            _ => {
                let expected: Vec<&str> = expected.split(' ').collect();
                logs();
                let (result, out) = run(&word);
                if let Some(result) = result {
                    let code = result.err().unwrap_or(EspErr(0)).0;
                    assert_eq!(format!("{code:x}"), expected[0], "result {}", context());
                }
                assert_eq!(out, expected[1], "text {}", context());
                let logs = logs();
                assert_eq!(format!("{:08x}", crc32(logs.as_bytes())), expected[2], "log\n{logs}{}", context());
                if expected[3] != "=" {
                    state = expected[3];
                }
                assert_eq!(state_text(), state, "state {}", context());
                flash(expected[4]);
            }
        }
    }
}
