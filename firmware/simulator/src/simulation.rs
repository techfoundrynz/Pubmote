//! The remote's surroundings: the rider's hands, the battery and the board on the other side of the radio.
//! Pure state on a clock that the caller gives, so that it can be tested without the firmware.
use crate::{
    commands::Command,
    devices::{SharedWorld, World},
    receiver::{Bms, Mac, Receiver},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

/// The address of the simulated board. The second bit marks it as not assigned to a maker.
pub const BOARD_MAC: Mac = [0x02, 0x50, 0x55, 0x42, 0x00, 0x01];
pub const BOARD_CHANNEL: u8 = 6;
/// The firmware reads the button every few milliseconds and debounces it.
const PRESS_MS: i64 = 80;
const GAP_MS: i64 = 80;
/// Longer than any press the firmware tells apart.
const LONG_PRESS_MS: i64 = 2500;

pub struct Simulation {
    pub world: SharedWorld,
    pub receiver: Receiver,
    pub rssi: i32,
    /// Percent. The caller turns it into a voltage, because the firmware owns the discharge curve.
    pub remote_battery: f32,
    pub stick: (f32, f32),
    pub button: bool,
    /// `button2` and `button3`.
    pub extra_buttons: [bool; 2],
    /// g and degrees per second, on the axes of the remote: x to the right, y up, z out of the screen.
    pub accel: [f32; 3],
    pub gyro: [f32; 3],
    animate: bool,
    speed_kmh: f32,
    pads: (bool, bool),
    /// Button changes that wait for their time.
    presses: VecDeque<(i64, bool)>,
    /// When a flick of the stick ends.
    flick_end: Option<i64>,
    last: i64,
}
impl Default for Simulation {
    fn default() -> Self {
        Simulation {
            world: Arc::new(Mutex::new(World::default())),
            receiver: Receiver::new(BOARD_MAC, BOARD_CHANNEL),
            rssi: -55,
            remote_battery: 95.0,
            stick: (0.0, 0.0),
            button: false,
            extra_buttons: [false; 2],
            accel: [0.0, 0.0, 1.0],
            gyro: [0.0; 3],
            animate: true,
            speed_kmh: 18.0,
            pads: (true, true),
            presses: VecDeque::new(),
            flick_end: None,
            last: 0,
        }
    }
}
impl Simulation {
    /// Commands that are not about the surroundings, such as `Screenshot`, do nothing.
    pub fn apply(&mut self, command: &Command, now: i64) {
        let world = || self.world.lock().unwrap();
        let telemetry = &mut self.receiver.telemetry;
        let axis = |value: f32| value.clamp(-1.0, 1.0);
        match *command {
            Command::Speed(speed) => (self.speed_kmh, self.animate) = (speed, false),
            Command::Battery(percent) => telemetry.battery = (percent / 100.0).clamp(0.0, 1.0),
            Command::Duty(percent) => telemetry.duty = percent / 100.0,
            Command::Vehicle(vehicle) => self.receiver.vehicle = vehicle,
            Command::BoardLights(flags) => self.receiver.lights = flags.map(|flags| [flags, 80, 30, 20, 100]),
            Command::BoardLock(state) => self.receiver.lock = state,
            Command::Bms(cells, volts, spread) => self.receiver.bms = Bms::new(cells, volts, spread),
            Command::BmsOld => self.receiver.bms.fresh = false,
            Command::RemoteBattery(percent) => self.remote_battery = percent.clamp(0.0, 100.0),
            Command::ChargeCurrent(ma) => world().charge_ma = ma as u16,
            Command::Charge(charge) => world().charge = charge,
            Command::Rssi(rssi) => self.rssi = rssi,
            Command::Connected(on) => self.receiver.on = on,
            Command::Animate(on) => self.animate = on,
            Command::LeftPad(on) => self.pads.0 = on,
            Command::RightPad(on) => self.pads.1 = on,
            Command::StickX(x) => self.stick.0 = axis(x),
            Command::StickY(y) => self.stick.1 = axis(y),
            Command::Stick(x, y) => self.stick = (axis(x), axis(y)),
            Command::Flick(x, y) => (self.stick, self.flick_end) = ((axis(x), axis(y)), Some(now + PRESS_MS)),
            Command::Touch(x, y) => world().touches = vec![(x, y)],
            Command::Release => world().touches.clear(),
            Command::Button(down) => {
                self.presses.clear();
                self.button = down;
            }
            Command::ExtraButton(index, down) => self.extra_buttons[index] = down,
            Command::Clicks(count) => {
                let mut at = now;
                for _ in 0..count {
                    self.presses.extend([(at, true), (at + PRESS_MS, false)]);
                    at += PRESS_MS + GAP_MS;
                }
            }
            Command::LongPress => self.presses.extend([(now, true), (now + LONG_PRESS_MS, false)]),
            Command::Tap(count) => world().taps = count.min(2),
            Command::Accel(accel) => self.accel = accel,
            Command::Gyro(gyro) => self.gyro = gyro,
            Command::Pair(code) => self.receiver.pair(code, now),
            Command::FinishPairing(accept) => self.receiver.finish_pairing(accept),
            Command::Screen(_) | Command::Screenshot(_) | Command::Status | Command::Console(_) => {}
            Command::Wait(_) | Command::Quit => {}
        }
    }
    /// Moves everything on to `now` (milliseconds).
    pub fn advance(&mut self, now: i64) {
        while let Some((_, down)) = self.presses.pop_front_if(|(at, _)| *at <= now) {
            self.button = down;
        }
        if self.flick_end.take_if(|at| *at <= now).is_some() {
            self.stick = (0.0, 0.0);
        }
        // The same ride as in the UI-only simulator.
        let kmh = match self.animate {
            true => 18.0 + 12.0 * (now as f32 / 1000.0 * 0.3).sin(),
            false => self.speed_kmh,
        };
        let telemetry = &mut self.receiver.telemetry;
        telemetry.speed = kmh / 3.6;
        telemetry.battery_utilization = kmh / 65.0;
        telemetry.phase_utilization = kmh / 65.0;
        // Bit 0 is the left footpad, bit 1 the right one.
        telemetry.switch_state = self.pads.0 as u8 | (self.pads.1 as u8) << 1;
        // Refloat: running, or stopped because nobody stands on the board. Only then the remote can be switched off.
        telemetry.state = match (self.receiver.lock, telemetry.switch_state) {
            (Some(1..=4 | 7), _) => 15,
            (_, 0) => 9,
            _ => 1,
        };
        if self.receiver.on {
            telemetry.distance += telemetry.speed * (now - self.last).max(0) as f32 / 1000.0;
        }
        self.last = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_are_timed() {
        let mut s = Simulation::default();
        s.apply(&Command::Clicks(2), 1000);
        let mut changes = Vec::new();
        for now in 1000..1500 {
            let before = s.button;
            s.advance(now);
            if s.button != before {
                changes.push((now, s.button));
            }
        }
        assert_eq!(changes, [(1000, true), (1080, false), (1160, true), (1240, false)]);
    }
    #[test]
    fn a_ride_covers_distance() {
        let mut s = Simulation::default();
        s.apply(&Command::Speed(36.0), 0);
        for now in (0..=10_000).step_by(20) {
            s.advance(now);
        }
        assert!((s.receiver.telemetry.speed - 10.0).abs() < 1e-3);
        assert!((s.receiver.telemetry.distance - 100.0).abs() < 0.1, "{}", s.receiver.telemetry.distance);
    }
    #[test]
    fn controls_change_the_surroundings() {
        let mut s = Simulation::default();
        s.apply(&Command::Touch(3, 4), 0);
        assert_eq!(s.world.lock().unwrap().touches, [(3, 4)]);
        s.apply(&Command::Release, 0);
        assert!(s.world.lock().unwrap().touches.is_empty());
        s.apply(&Command::Stick(2.0, -0.5), 0);
        assert_eq!(s.stick, (1.0, -0.5));
        s.apply(&Command::Flick(0.0, 1.0), 10);
        s.advance(20);
        assert_eq!(s.stick, (0.0, 1.0));
        s.advance(90);
        assert_eq!(s.stick, (0.0, 0.0));
        s.apply(&Command::RightPad(false), 0);
        s.advance(0);
        assert_eq!((s.receiver.telemetry.switch_state, s.receiver.telemetry.state), (1, 1));
        s.apply(&Command::LeftPad(false), 0);
        s.advance(0);
        assert_eq!((s.receiver.telemetry.switch_state, s.receiver.telemetry.state), (0, 9));
    }
}
