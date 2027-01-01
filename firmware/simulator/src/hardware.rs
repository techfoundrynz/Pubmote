//! Connects the surroundings ([`Simulation`]) to the firmware's hardware layer: chips to the I2C bus,
//! levels to pins, packets to the radio.
use crate::{
    commands::Command,
    devices::{self, Charge, Chip, SharedWorld},
    receiver::{BLE, Mac},
    simulation::Simulation,
};
use pm_board as board;
use pm_hal::fake::{adc, espnow, gpio, i2c, lcd, sleep, ulp};
use pm_services::charge::charge_driver::battery_mv_to_percent;
use pm_simulator_link::Picture;

/// The remote's address, as the radio and the board know it.
pub const REMOTE_MAC: Mac = [0x02, 0x50, 0x55, 0x42, 0x00, 0x02];

/// The chips that this board has, by their address.
fn chips(world: &SharedWorld) -> Vec<(u8, Chip)> {
    let mut chips = Vec::new();
    let mut add = |present: bool, address: u8, chip: fn(&SharedWorld) -> Chip| {
        if present {
            chips.push((address, chip(world)));
        }
    };
    add(board::TP_CST816S, 0x15, devices::cst816s);
    add(board::TP_FT3168, 0x38, devices::ft5x06);
    add(board::TP_CST9217, 0x5A, devices::cst9217);
    add(board::PMU_SY6970, 0x6A, devices::sy6970);
    add(board::PMU_AXP2101, 0x34, devices::axp2101);
    add(board::IMU_QMI8658, board::QMI8658_ADDR as u8, devices::qmi8658);
    add(board::HAPTIC_DRV2605, 0x5A, devices::drv2605);
    chips
}
pub fn attach(world: &SharedWorld) {
    for (address, mut chip) in chips(world) {
        let transfer = move |write: &[u8], read: &mut [u8]| {
            chip.transfer(write, read);
            Ok(())
        };
        i2c::attach(address, Box::new(transfer));
    }
    lcd::record(false);
    lcd::attach_panel(
        board::HOR_RES as usize,
        board::VER_RES as usize,
        (board::PANEL_X_GAP as usize, board::PANEL_Y_GAP as usize),
    );
    lcd::set_completion(lcd::Completion::Immediate);
}
/// The start is a wake from deep sleep, by the "button" or the "charger".
pub fn wake(by: &str, simulation: &mut Simulation, now: i64) {
    let pin = if by == "charger" {
        simulation.apply(&Command::Charge(Charge::Charging), now);
        board::PMU_INT
    } else {
        // The coprocessor has timed the press, which goes on for a moment. These are its words 126 and 127:
        // confirmed, after enough samples.
        ulp::start(&[(126, 2), (127, 0)]);
        simulation.apply(&Command::LongPress, now);
        board::PRIMARY_BUTTON
    };
    sleep::set_wakeup(pm_hal::wakeup::EXT1, pin.map_or(0, |pin| 1 << pin));
}
/// The lowest voltage that the firmware shows as this many percent.
fn battery_mv(percent: f32) -> u16 {
    (board::MIN_BATTERY_VOLTAGE..board::MAX_BATTERY_VOLTAGE)
        .find(|mv| battery_mv_to_percent(*mv) as f32 >= percent)
        .unwrap_or(board::MAX_BATTERY_VOLTAGE)
}
/// From the axes of the remote to those of the sensor: undoes what the firmware does without a calibration.
fn sensor_axes([x, y, z]: [f32; 3]) -> [f32; 3] {
    let turn = |value: f32, inverted: bool| if inverted { -value } else { value };
    let (x, y) = (turn(x, board::IMU_INVERT_X), turn(y, board::IMU_INVERT_Y));
    let (x, y) = if board::IMU_SWAP_XY { (y, x) } else { (x, y) };
    [x, y, turn(z, board::IMU_INVERT_Z)]
}
/// Puts the state of the surroundings on the pins.
pub fn drive_pins(simulation: &Simulation) {
    // The stick of such a board is mounted the other way round, so "up" is always up here.
    let raw = |value: f32, inverted: bool| (if inverted { -value } else { value } * 2047.0) as i32 + 2048;
    if let Some(pin) = board::JOYSTICK_X {
        adc::set(pin, raw(simulation.stick.0, board::INVERT_X_AXIS));
    }
    if let Some(pin) = board::JOYSTICK_Y {
        adc::set(pin, raw(simulation.stick.1, board::INVERT_Y_AXIS));
    }
    if let Some(pin) = board::PRIMARY_BUTTON {
        gpio::drive(pin, simulation.button == (board::JOYSTICK_BUTTON_LEVEL != 0));
    }
    for (button, down) in board::EXTRA_BUTTONS.into_iter().zip(simulation.extra_buttons) {
        if let Some(button) = button {
            gpio::drive(button.pin, down == (button.active_level != 0));
        }
    }
    let mut world = simulation.world.lock().unwrap();
    world.battery_mv = battery_mv(simulation.remote_battery);
    world.accel = sensor_axes(simulation.accel);
    world.gyro = sensor_axes(simulation.gyro);
    if let Some(pin) = board::TP_INT {
        // The controller pulls the line low while a finger is on the panel.
        gpio::drive(pin, world.touches.is_empty());
    }
    if let Some(pin) = board::PMU_INT {
        gpio::drive(pin, world.charge == Charge::Unplugged);
    }
}
/// Carries packets in both directions, and tells the firmware that each of its packets arrived or not.
pub fn exchange_packets(simulation: &mut Simulation, now: i64) {
    let sent = espnow::with(|radio| {
        // Lists for tests, which would only grow here.
        radio.calls.clear();
        radio.events.clear();
        std::mem::take(&mut radio.sent)
    });
    let mut answers = Vec::new();
    for (to, data) in sent {
        let receiver = &mut simulation.receiver;
        let arrives = receiver.on && (to == receiver.mac || to == crate::receiver::BROADCAST);
        // A broadcast has no acknowledgement, so it always counts as sent.
        espnow::send_done(&to, arrives || to == crate::receiver::BROADCAST);
        if arrives {
            answers.extend(receiver.receive(REMOTE_MAC, &data, now));
        }
    }
    answers.extend(simulation.receiver.run(now));
    let receiver = &simulation.receiver;
    for packet in answers.into_iter().filter(|p| p.to != BLE) {
        espnow::receive(&receiver.mac, &packet.data, receiver.channel, simulation.rssi);
    }
}
/// The panel is mounted upside down. The window and the pictures show it as the user holds it.
const UPSIDE_DOWN: bool = board::DISP_ROTATION == 180;
/// The place on the panel under this place of the picture.
pub fn on_panel((x, y): (u16, u16)) -> (u16, u16) {
    if !UPSIDE_DOWN {
        return (x, y);
    }
    ((board::HOR_RES as u16 - 1).saturating_sub(x), (board::VER_RES as u16 - 1).saturating_sub(y))
}
/// What the panel shows, and how many times something was drawn.
pub fn picture() -> (usize, Picture) {
    let mut panel = lcd::panel();
    if UPSIDE_DOWN {
        panel.pixels.reverse();
    }
    let on = panel.on && !panel.asleep;
    (panel.draws, Picture { width: panel.width as u16, height: panel.height as u16, on, pixels: panel.pixels })
}
