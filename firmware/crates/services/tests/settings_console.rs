//! The `settings` and `save_settings` commands. `tests/golden/console/settings.txt` has their replies as recorded
//! from the C++ firmware 0.12.1.
mod settings_platform;
use embassy_futures::poll_once;
use pm_board::{BUZZER_ENABLED, EXTRA_BUTTONS, HAPTIC_ENABLED, IMU_ENABLED};
use pm_control::adc::*;
use pm_core::{command_line::split_arguments, json::Json};
use pm_hal::{
    EspErr, NvsValue,
    fake::{self, nvs},
};
use pm_services::settings_console::*;
use pm_settings::{input_pins::*, input_state::*, records::*, schema::*, state::*, types::*};
use settings_platform::*;
use std::{pin::pin, sync::atomic::Ordering::SeqCst};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/console/settings.txt");

fn start() -> pm_hal::fake::Guard {
    let guard = fake::start();
    settings_platform::reset();
    refreshed();
    guard
}
/// The settings before a change that the UI has not seen.
fn refreshed() -> Option<DeviceSettings> {
    match poll_once(pin!(settings_device_changed())) {
        std::task::Poll::Ready(previous) => Some(previous),
        std::task::Poll::Pending => None,
    }
}
fn run(line: &str) -> (String, i32) {
    let argv = split_arguments(line);
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    match argv[0] {
        "settings" => get_settings_reply(&argv, &STUBS),
        _ => save_reply(&argv),
    }
}
fn save_reply(argv: &[&str]) -> (String, i32) {
    pm_hal::exec::block_on(save_settings_reply(argv, &STUBS))
}
fn save(json: &str) -> i32 {
    save_reply(&["save_settings", json]).1
}
fn describe() -> Json {
    Json::parse(&settings_describe_json(&STUBS, None)).unwrap()
}
fn field(metadata: &Json, key: &str) -> Json {
    let fields = metadata.get("fields").unwrap().as_array().unwrap();
    fields.iter().find(|field| field.get("key").unwrap().as_str() == Some(key)).unwrap().clone()
}
fn value(key: &str) -> Option<f64> {
    describe().get("values").unwrap().get(key).map(|value| value.as_number().unwrap())
}
/// Number of NVS values of device preferences.
fn stored(key: &str) -> Option<u32> {
    nvs::dump().into_iter().find(|((_, name), _)| name == key).map(|(_, value)| match value {
        NvsValue::U32(value) => value,
        other => panic!("{key} is {other:?}"),
    })
}

#[test]
fn replies_match_the_recording() {
    if !IMU_ENABLED || EXTRA_BUTTONS.iter().any(Option::is_some) {
        return println!("Skipped: the recording is for a board with an IMU and one button");
    }
    let _g = start();
    let golden = std::fs::read_to_string(GOLDEN).unwrap();
    let mut lines = golden.lines();
    // These settings came after the recording.
    let without_new = |mut text: String| {
        for (key, value) in
            [("hbm_mode", r#""hbm_mode":0,"#), ("haptics", r#""haptics":1,"#), ("conn_alerts", r#""conn_alerts":0,"#)]
        {
            if let Some(start) = text.find(&format!(r#"{{"key":"{key}""#)) {
                let end = start + text[start..].find(r#"},{"key""#).unwrap() + 2;
                text.replace_range(start..end, "");
            }
            text = text.replace(value, "");
        }
        text
    };
    let run = |command: &str| {
        let (reply, code) = run(command);
        (without_new(reply), code)
    };
    assert_eq!(run("settings"), (lines.next().unwrap().into(), 0));
    let (mut commands, mut refreshes) = (0, 0);
    while let Some(command) = lines.next() {
        let command = command.strip_prefix("> ").unwrap();
        let (reply, code) = run(command);
        assert_eq!(reply, lines.next().unwrap(), "{command}");
        refreshes += refreshed().is_some() as u32;
        let state = without_new(settings_describe_json(&STUBS, None));
        let values = &state[state.find("\"values\"").unwrap()..];
        let timer_resets = TIMER_RESETS.load(SeqCst);
        assert_eq!(format!("{code} {refreshes} {timer_resets} {values}"), lines.next().unwrap(), "{command}");
        commands += 1;
    }
    assert_eq!(commands, 472);
}

#[test]
fn accepts_and_rejects() {
    let _g = start();
    let applies = || APPLIES.load(SeqCst);
    assert_eq!(save(r#"{"wifi_ssid":"hello","js_x_gpio":1,"js_y_gpio":2}"#), 0);
    assert_eq!((applies(), get_wifi_ssid().as_str()), (1, "hello"));
    assert_eq!((save(r#"{"js_x_gpio":1}"#), applies()), (0, 1));
    let before = nvs::dump();
    for bad in [
        "{} garbage",
        "[]",
        "null",
        "{",
        r#"{"unknown":1}"#,
        r#"{"wifi_ssid":{"nested":{}}}"#,
        r#"{"wifi_ssid":[[[[]]]]}"#,
        r#"{"wifi_ssid":true}"#,
        r#"{"js_x_gpio":1.5}"#,
        r#"{"js_x_gpio":"1"}"#,
        r#"{"js_x_gpio":64}"#,
        r#"{"js_x_gpio":-2}"#,
        r#"{"js_x_gpio":3}"#,
        r#"{"btn1_gpio":1}"#,
        r#"{"btn1_level":2}"#,
        r#"{"wifi_ssid":"123456789012345678901234567890123"}"#,
        r#"{"wifi_ssid":"bad\u0000suffix"}"#,
        r#"{"wifi_ssid\u0000suffix":"bad"}"#,
        r#"{"wifi_ssid":"changed","js_y_gpio":1}"#,
        r#"{"wifi_ssid":"first","wifi_ssid":"duplicate"}"#,
    ] {
        assert_ne!(save(bad), 0, "{bad}");
        assert_eq!(applies(), 1);
        assert_eq!(nvs::dump(), before, "{bad}");
    }
    let duplicate = save_reply(&["save_settings", r#"{"js_y_gpio":1}"#]).0;
    assert_eq!(duplicate, r#"{"kind":"settings_result","version":1,"ok":false,"error":"duplicate axis"}"#);

    assert_eq!(save(r#"{"wifi_password":"literal \\u0000"}"#), 0);
    assert_eq!(get_wifi_password(), "literal \\u0000");
    assert_eq!(run(r#"save_settings "{\"wifi_ssid\":\"  a \\\"b\\\" \\\\ c  \"}""#).1, 0);
    assert_eq!(get_wifi_ssid(), "  a \"b\" \\ c  ");
    assert_eq!(run(r#"save_settings "{\"wifi_ssid\":\"tagged\"}" r1-a_B"#).1, 0);
    assert_eq!(get_wifi_ssid(), "tagged");
    assert_eq!(run("settings r1").1, 0);
    for bad_id in ["", "has space", "quo\"te", "123456789012345678901234567890123"] {
        let argv = ["save_settings", r#"{"wifi_ssid":"rejected"}"#, bad_id];
        assert_ne!(save_reply(&argv).1, 0);
        assert_eq!(get_wifi_ssid(), "tagged");
        assert_ne!(get_settings_reply(&["settings", bad_id], &STUBS).1, 0);
    }

    nvs::fail_writes(Some(EspErr::FAIL));
    assert_ne!(save(r#"{"wifi_ssid":"failure"}"#), 0);
    nvs::fail_writes(None);
    FAIL_APPLY.store(true, SeqCst);
    let before = nvs::dump();
    let reply = save_reply(&["", r#"{"wifi_ssid":"unchanged","js_x_gpio":-1}"#]);
    assert_eq!(
        reply,
        (r#"{"kind":"settings_result","version":1,"ok":false,"error":"Failed to apply input pins"}"#.into(), -1)
    );
    assert_eq!(nvs::dump(), before);

    settings_save_string("wifi_ssid", "typed save").unwrap();
    assert_eq!(get_wifi_ssid(), "typed save");
    for (key, text) in [("wifi_ssid", "123456789012345678901234567890123"), ("unknown", "value"), ("js_x_gpio", "1")] {
        assert_eq!(settings_save_string(key, text), Err(EspErr::INVALID_ARG));
    }
}

#[test]
fn calibration_needed() {
    let pins = InputPinSettings { js_x_gpio: 1, js_y_gpio: 2, btn1_gpio: 3, btn1_active_level: 0 };
    let mut calibration = CalibrationSettings {
        x_min: 10,
        x_max: 4000,
        x_center: 2000,
        y_min: 20,
        y_max: 3900,
        y_center: 2100,
        ..SettingsSnapshot::ZERO.calibration
    };
    assert!(!settings_calibration_needed(&pins, &calibration));
    settings_reset_calibration(&mut calibration, false, true);
    assert!(settings_calibration_needed(&pins, &calibration));
    let no_y = InputPinSettings { js_y_gpio: INPUT_PIN_DISABLED, ..pins };
    assert!(!settings_calibration_needed(&no_y, &calibration));
    settings_reset_calibration(&mut calibration, true, false);
    assert!(settings_calibration_needed(&no_y, &calibration));
}

/// A failed or damaged write never leaves new pins with an old calibration.
#[test]
fn pins_and_calibration_are_one_record() {
    let _g = start();
    save(r#"{"js_x_gpio":1,"js_y_gpio":2}"#);
    let pins = settings_get_pins();
    store_input_pins(&pins).unwrap();
    assert_eq!(settings_load_input_state().unwrap().0, pins);
    nvs::fail_key(Some("input_state"), false);
    assert!(store_input_pins(&pins).is_err());
    nvs::fail_key(None, false);

    let mut calibration = settings_get_calibration();
    (calibration.x_center, calibration.y_center) = (1900, 2200);
    settings_set_calibration(&calibration);
    settings_store_input_state(&pins, &calibration).unwrap();
    let mut next = pins;
    next.js_x_gpio = -1;
    nvs::fail_key(Some("input_state"), false);
    assert!(store_input_pins(&next).is_err());
    let (loaded, stored) = settings_load_input_state().unwrap();
    assert_eq!((loaded.js_x_gpio, stored.x_center), (1, 1900));
    // A commit error can leave the new blob durable. It must still be a complete pair.
    nvs::fail_key(Some("input_state"), true);
    assert!(store_input_pins(&next).is_err());
    nvs::fail_key(None, false);
    assert_eq!((settings_get_pins().js_x_gpio, settings_get_calibration().x_center), (1, 1900));
    let (loaded, stored) = settings_load_input_state().unwrap();
    assert_eq!((loaded.js_x_gpio, stored.x_center), (-1, STICK_MID_VAL as u16));
    assert_eq!((stored.y_center, stored.deadband), (2200, STICK_DEADBAND as u16));
    // Truncated or future records are errors, so the caller keeps its defaults.
    let blob = |blob: &[u8]| pm_settings::store::nvs_write_blob("input_state", blob).unwrap();
    blob(&[1, 0, 0, 0]);
    assert!(settings_load_input_state().is_err());
    settings_store_input_state(&pins, &calibration).unwrap();
    let Some((_, NvsValue::Blob(mut record))) = nvs::dump().into_iter().find(|((_, key), _)| key == "input_state")
    else {
        panic!("no record");
    };
    record[0] = 99;
    blob(&record);
    assert!(settings_load_input_state().is_err());
}

#[test]
fn records_and_pairing() {
    let _g = start();
    save(r#"{"js_x_gpio":1,"js_y_gpio":2}"#);
    let metadata = describe();
    assert_eq!(metadata.get("version").unwrap().as_number(), Some(SETTINGS_VERSION as f64));
    let count = 32
        + if IMU_ENABLED { 8 } else { 0 }
        + HAPTIC_ENABLED as usize
        + (BUZZER_ENABLED || HAPTIC_ENABLED) as usize
        + 4 * EXTRA_BUTTONS.iter().flatten().count();
    assert_eq!(metadata.get("fields").unwrap().as_array().unwrap().len(), count);
    assert_eq!(field(&metadata, "stick_x_min").get("readOnly"), Some(&Json::Bool(true)));
    assert_eq!(field(&metadata, "bl_level").get("readOnly"), Some(&Json::Bool(false)));
    let led = field(&metadata, "led_mode").get("options").unwrap().as_array().unwrap()[1].clone();
    assert_eq!(led.get("label").unwrap().as_str(), Some("Solid"));
    let boards = field(&metadata, "paired_boards");
    assert_eq!(boards.get("type").unwrap().as_str(), Some("list"));
    assert_eq!(boards.get("maxItems").unwrap().as_number(), Some(MAX_PAIRED_DEVICES as f64));
    assert_eq!(boards.get("items").unwrap().as_array().unwrap().len(), 5);
    let imu_values = (value("imu_offset_x"), value("imu_invert_z"));
    assert_eq!(imu_values, if IMU_ENABLED { (Some(250.0), Some(1.0)) } else { (None, None) });
    let paired =
        |metadata: &Json| metadata.get("values").unwrap().get("paired_boards").unwrap().as_array().unwrap().to_vec();
    assert!(paired(&metadata).is_empty());
    assert_eq!(value("default_board"), Some(-1.0));

    assert_eq!(save(r#"{"stick_x_min":123,"stick_expo":250}"#), 0);
    let (_, stored) = settings_load_input_state().unwrap();
    assert_eq!((stored.x_min, stored.expo), (123, 2.5));
    assert_eq!(settings_get_calibration().x_min, 123);
    let imu_saved = save(r#"{"imu_offset_x":-1500,"imu_swap_xy":1}"#) == 0;
    assert_eq!((imu_saved, IMU_SAVES.load(SeqCst)), (IMU_ENABLED, IMU_ENABLED as _));
    let imu = settings_get_imu();
    assert!(!IMU_ENABLED || imu.accel_x_offset == -1.5 && imu.swap_xy);
    assert!(save(r#"{"imu_offset_x":1000001}"#) != 0 && save(r#"{"stick_invert_x":2}"#) != 0);
    assert_eq!(settings_get_imu().accel_x_offset, imu.accel_x_offset);

    // A remap resets the moved axis, then the patch's own calibration wins.
    assert_eq!(save(r#"{"js_x_gpio":1,"js_y_gpio":2}"#), 0);
    assert_eq!(save(r#"{"js_x_gpio":-1,"stick_x_min":55}"#), 0);
    let calibration = settings_get_calibration();
    assert_eq!((calibration.x_min, calibration.x_max), (55, STICK_MAX_VAL as u16));

    let replacements = || PAIRING_REPLACEMENTS.load(SeqCst);
    let two_boards = r#"{"paired_boards":[
        {"mac":"aa:bb:cc:dd:ee:01","transport":0,"channel":6,"secret":4294967295,"vehicle":1},
        {"mac":"AA:BB:CC:DD:EE:02","transport":1,"channel":3,"secret":7,"vehicle":4}],"default_board":1}"#;
    assert_eq!((save(two_boards), replacements()), (0, 1));
    let pairing = settings_get_pairing();
    assert_eq!((pairing.device_count, pairing.default_index), (2, 1));
    assert_eq!((pairing.devices[0].mac[5], pairing.devices[0].secret_code), (1, u32::MAX));
    assert_eq!((pairing.devices[1].channel, pairing.devices[1].vehicle_type), (0x83, 4));
    assert_eq!((save(two_boards), replacements()), (0, 1));
    let board = paired(&describe())[1].clone();
    assert_eq!(board.get("mac").unwrap().as_str(), Some("AA:BB:CC:DD:EE:02"));
    assert_eq!(board.get("transport").unwrap().as_number(), Some(1.0));
    assert_eq!(board.get("channel").unwrap().as_number(), Some(3.0));

    for bad in [
        r#"{"paired_boards":[{"mac":"AA:BB:CC:DD:EE:G0","transport":0,"channel":1,"secret":1,"vehicle":0}]}"#,
        r#"{"paired_boards":[{"mac":"AA:BB:CC:DD:EE:00","transport":0,"channel":1,"secret":1}]}"#,
        r#"{"paired_boards":[{"mac":"AA:BB:CC:DD:EE:00","transport":0,"channel":1,"secret":1,"vehicle":0,"extra":1}]}"#,
        r#"{"paired_boards":[{"mac":"AA:BB:CC:DD:EE:00","transport":2,"channel":1,"secret":1,"vehicle":0}]}"#,
        r#"{"paired_boards":[{"mac":"AA:BB:CC:DD:EE:00","transport":0,"channel":128,"secret":1,"vehicle":0}]}"#,
        r#"{"paired_boards":[{"mac":"AA:BB:CC:DD:EE:00","transport":0,"channel":1,"secret":1,"vehicle":0},{"mac":"aa:bb:cc:dd:ee:00","transport":0,"channel":1,"secret":1,"vehicle":0}]}"#,
        r#"{"paired_boards":[{},{},{},{},{},{}]}"#,
        r#"{"paired_boards":[[1]]}"#,
        r#"{"paired_boards":[{"mac":{}}]}"#,
        r#"{"paired_boards":{}}"#,
        r#"{"default_board":2}"#,
        r#"{"default_board":-2}"#,
    ] {
        assert_ne!(save(bad), 0, "{bad}");
    }
    assert_eq!((settings_get_pairing().device_count, replacements()), (2, 1));
    // A shorter list without a default keeps the index valid.
    let one =
        r#"{"paired_boards":[{"mac":"AA:BB:CC:DD:EE:01","transport":0,"channel":6,"secret":4294967295,"vehicle":1}]}"#;
    assert_eq!(save(one), 0);
    let pairing = settings_get_pairing();
    assert_eq!((pairing.device_count, pairing.default_index, replacements()), (1, 0, 2));
    assert_eq!((save(r#"{"paired_boards":[]}"#), settings_get_pairing().default_index), (0, -1));
}

#[test]
fn device_preferences() {
    let _g = start();
    const KEYS: [&str; 17] = [
        "bl_level",
        "screen_rotation",
        "theme_color",
        "battery_display",
        "sec_stat_disp",
        "dimming_mode",
        "auto_off_time",
        "pocket_mode",
        "temp_units",
        "distance_units",
        "startup_sound",
        "stats_dp",
        "led_mode",
        "haptics",
        "conn_alerts",
        "btn1_dblhold",
        "hbm_mode",
    ];
    let values = || KEYS.map(stored);
    settings_save_device_preferences().unwrap();
    let mut expected = [Some(0); 17];
    expected[0] = Some(200);
    expected[13] = Some(1);
    assert_eq!(values(), expected);
    let dimming = if IMU_ENABLED { 2 } else { 0 };
    let all = r#"{"bl_level":10,"screen_rotation":3,"theme_color":16777215,"battery_display":1,"sec_stat_disp":2,"dimming_mode":DIMMING,"auto_off_time":5,"pocket_mode":1,"temp_units":1,"distance_units":1,"startup_sound":2,"stats_dp":1,"led_mode":2,"conn_alerts":1,"btn1_dblhold":3,"hbm_mode":2}"#;
    assert_eq!(save(&all.replace("DIMMING", &dimming.to_string())), 0);
    let all_changed = [10, 3, 16_777_215, 1, 2, dimming, 5, 1, 1, 1, 2, 1, 2, 1, 1, 3, 2].map(Some);
    assert_eq!(values(), all_changed);
    assert_eq!(TIMER_RESETS.load(SeqCst), 1);
    let device = settings_get_device();
    assert_eq!((device.bl_level, device.theme_color), (10, 16_777_215));
    assert_eq!(refreshed().unwrap().bl_level, 200);
    assert_eq!((save(r#"{"bl_level":10}"#), values(), refreshed()), (0, all_changed, None));
    assert_eq!((value("bl_level"), value("theme_color")), (Some(10.0), Some(16_777_215.0)));
    for bad in [
        r#"{"bl_level":9}"#,
        r#"{"bl_level":256}"#,
        r#"{"bl_level":10.5}"#,
        r#"{"theme_color":-1}"#,
        r#"{"theme_color":16777216}"#,
        r#"{"screen_rotation":4}"#,
        r#"{"auto_off_time":6}"#,
        r#"{"pocket_mode":2}"#,
        r#"{"temp_units":2}"#,
        r#"{"distance_units":2}"#,
        r#"{"startup_sound":3}"#,
        r#"{"stats_dp":3}"#,
        r#"{"conn_alerts":2}"#,
        r#"{"btn1_dblhold":4}"#,
        r#"{"dimming_mode":3}"#,
        r#"{"hbm_mode":3}"#,
        r#"{"led_mode":3}"#,
        r#"{"battery_display":2}"#,
        r#"{"sec_stat_disp":3}"#,
        r#"{"bl_level":20,"wifi_ssid":false}"#,
    ] {
        assert_ne!(save(bad), 0, "{bad}");
        assert_eq!(values(), all_changed);
    }
    nvs::fail_writes(Some(EspErr::FAIL));
    assert_ne!(save(r#"{"bl_level":255}"#), 0);
    assert!(settings_save_device_preferences().is_err());
    nvs::fail_writes(None);
    assert_eq!((settings_get_device().bl_level, refreshed()), (10, None));

    // A later write fails: the earlier change stays and is shown.
    nvs::fail_key(Some("screen_rotation"), false);
    let reply = save_reply(&["", r#"{"bl_level":255,"screen_rotation":1}"#]).0;
    assert!(reply.contains("Failed to persist settings; reload to check applied values"));
    let device = settings_get_device();
    assert_eq!((device.bl_level, device.screen_rotation), (255, ScreenRotation::R270));
    assert_eq!((stored("bl_level"), stored("screen_rotation")), (Some(255), Some(3)));
    assert_eq!(refreshed().unwrap().bl_level, 10);
    nvs::fail_key(None, false);

    SUPPORTS_HBM.store(false, SeqCst);
    SUPPORTS_LED.store(false, SeqCst);
    // Dimming also works on displays without HBM, if there is an IMU.
    assert_eq!(save(r#"{"dimming_mode":1}"#) == 0, IMU_ENABLED);
    for bad in [r#"{"hbm_mode":1}"#, r#"{"hbm_mode":2}"#, r#"{"led_mode":1}"#] {
        assert_ne!(save(bad), 0);
    }
    assert_eq!((value("dimming_mode"), value("hbm_mode")), (IMU_ENABLED.then_some(1.0), None));
    assert_eq!(value("led_mode"), None);
    // The mode of missing hardware is kept.
    settings_save_device_preferences().unwrap();
    assert_eq!(stored("led_mode"), Some(2));
    settings_set_bl_level(9);
    assert_eq!(settings_save_device_preferences(), Err(EspErr::INVALID_ARG));
}

/// Only the buttons that the board has are settings.
#[test]
fn roles_of_the_other_buttons() {
    let _g = start();
    settings_init(&CHECKS);
    for (index, button) in EXTRA_BUTTONS.into_iter().enumerate() {
        for (press, name) in ["press", "double", "dblhold", "long"].into_iter().enumerate() {
            let key = &format!("btn{}_{name}", index + 2);
            let roles = || settings_get_device().button_roles.map(|roles| roles.map(|role| role as u32));
            let role = || roles()[index][press];
            let save = |value: u32| save(&format!("{{\"{key}\":{value}}}")) == 0;
            let Some(button) = button else {
                assert!(!save(1));
                assert_eq!(value(key), None);
                continue;
            };
            let mut expected = roles();
            for number in [3, 0, 2] {
                assert!(save(number));
                expected[index][press] = number;
                assert_eq!((roles(), stored(key), value(key)), (expected, Some(number), Some(number as f64)));
            }
            assert!(!save(ButtonRole::COUNT as u32));
            settings_init(&CHECKS); // Reads what was written.
            assert_eq!(roles(), expected);
            // A new remote has the role of the board file, one from a newer version none.
            pm_hal::nvs::erase_key("nvs", key).unwrap();
            settings_init(&CHECKS);
            assert_eq!(role(), button.roles[press] as u32);
            pm_hal::nvs::set("nvs", key, &NvsValue::U32(99)).unwrap();
            settings_init(&CHECKS);
            assert_eq!(role(), 0);
        }
    }
}

#[test]
fn two_changes_before_the_ui_looks_count_as_one() {
    let _g = start();
    assert_eq!(save(r#"{"bl_level":20}"#), 0);
    assert_eq!(save(r#"{"bl_level":30}"#), 0);
    assert_eq!((refreshed().unwrap().bl_level, refreshed()), (200, None));
}
