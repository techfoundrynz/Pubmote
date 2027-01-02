//! The board side of the radio link: a model of `lib_pubmote/pubmote.lisp` in the repository
//! express_accessories. It only turns received packets and the time into packets to send, so it runs the same on a
//! test clock.
pub type Mac = [u8; 6];
/// Where packets for every remote go.
pub const BROADCAST: Mac = [0xFF; 6];
/// Stands for the BLE link, as in the Lisp code, where BLE remotes have no address.
pub const BLE: Mac = [0; 6];

const MAGIC: u8 = 169;
const API_VERSION: u16 = 2;
const COMMAND_VERSION: u8 = 0;
const COMMAND_RECEIVER_VERSION: u8 = 5;
const COMMAND_PAIR_INIT: u8 = 10;
const COMMAND_PAIR_BOND: u8 = 11;
const COMMAND_PAIR_COMPLETE: u8 = 12;
const COMMAND_CORE_DATA: u8 = 100;
const COMMAND_LIGHTS: u8 = 101;
const COMMAND_LOCK: u8 = 104;
const COMMAND_BMS_SUMMARY: u8 = 102;
const COMMAND_BMS_CELLS: u8 = 103;
const COMMAND_INPUT: u8 = 150;
const COMMAND_SET_LIGHTS: u8 = 151;
const COMMAND_SET_LOCK: u8 = 153;
const COMMAND_GET_BMS: u8 = 152;
const PAIRING_TIMEOUT_MS: i64 = 60_000;
/// Telemetry stops when the remote has been quiet for this long.
const ACTIVITY_MS: i64 = 1000;

/// The BMS of the board.
#[derive(Clone, Default, Debug)]
pub struct Bms {
    /// mV. Bit 15 is set for a cell that is balancing.
    pub cells: Vec<u16>,
    pub fresh: bool,
}
impl Bms {
    /// All cells are at most half of `spread` away from `volts`. The highest one is balancing.
    pub fn new(count: usize, volts: f32, spread: f32) -> Bms {
        // Mixes the cells, so that they do not look sorted.
        let place = |i: usize| (i * 7 + 3) % count.max(1);
        let volts = |i| volts + spread * (place(i) as f32 / count.saturating_sub(1).max(1) as f32 - 0.5);
        let mut cells: Vec<u16> = (0..count).map(|i| (volts(i) * 1000.0).round() as u16).collect();
        if let Some(highest) = cells.iter_mut().max() {
            *highest |= 0x8000;
        }
        Bms { cells, fresh: true }
    }
    fn millivolts(&self) -> impl Iterator<Item = u16> {
        self.cells.iter().map(|cell| cell & 0x7FFF)
    }
    /// `charge` is from 0 to 1.
    fn summary(&self, charge: f32) -> Vec<u8> {
        let sum: u32 = self.millivolts().map(u32::from).sum();
        let ends = [self.millivolts().min(), self.millivolts().max()].map(Option::unwrap_or_default);
        let mut out = vec![self.cells.len() as u8, 4 | 64 | self.fresh as u8, (charge * 100.0).round() as u8];
        out.extend(((sum / 10) as u16).to_be_bytes());
        out.extend(32i16.to_be_bytes()); // 3.2 A
        out.extend(ends.map(u16::to_be_bytes).as_flattened());
        out.extend([31, 28]);
        out
    }
    fn part(&self, from: usize) -> Vec<u8> {
        self.cells.iter().skip(from).take(24).flat_map(|cell| cell.to_be_bytes()).collect()
    }
}

#[derive(Clone, Debug)]
pub struct Telemetry {
    pub fault: u8,
    pub pitch: f32,
    pub roll: f32,
    pub state: u8,
    pub switch_state: u8,
    pub voltage: f32,
    pub rpm: i16,
    /// Metres per second.
    pub speed: f32,
    pub current: f32,
    /// 0 to 1.
    pub duty: f32,
    /// -1 to 1. Negative while braking.
    pub phase_utilization: f32,
    pub battery_utilization: f32,
    /// Metres.
    pub distance: f32,
    pub controller_temperature: f32,
    pub motor_temperature: f32,
    pub odometer: u32,
    /// 0 to 1.
    pub battery: f32,
}
impl Default for Telemetry {
    fn default() -> Self {
        Telemetry {
            fault: 0,
            pitch: 0.0,
            roll: 0.0,
            state: 1, // running
            switch_state: 2,
            voltage: 75.0,
            rpm: 0,
            speed: 0.0,
            current: 0.0,
            duty: 0.0,
            phase_utilization: 0.0,
            battery_utilization: 0.0,
            distance: 0.0,
            controller_temperature: 35.0,
            motor_temperature: 40.0,
            odometer: 0,
            battery: 0.82,
        }
    }
}
/// The last stick packet.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Input {
    pub y: f32,
    pub x: f32,
    pub c: bool,
    pub z: bool,
    pub reversed: bool,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Packet {
    pub to: Mac,
    pub data: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pairing {
    Idle,
    /// Broadcasts until a remote answers.
    Initiated,
    /// The code is on both screens, and the rider has to accept.
    Bonding,
}
/// Flags of the answer: on, set up, with a high beam and a status bar.
pub const LIGHTS_READY: u8 = 1 | 4 | 8 | 32;
pub struct Receiver {
    pub mac: Mac,
    pub channel: u8,
    pub secret: i32,
    pub vehicle: u8,
    pub telemetry: Telemetry,
    /// Flags, riding, idle, status bar and maximum brightness. `None`: Float Accessories is too old to know the request.
    pub lights: Option<[u8; 5]>,
    /// The state of the lock: 0 unlocked, 1 locked, 2 moved, 3 alarm, 4 disabled by other means, 6 riding, 7 locked after an alarm. `None`: too old, as with the lights.
    pub lock: Option<u8>,
    pub bms: Bms,
    /// Packets per second, `pubmote-loop-delay` in the Lisp code.
    pub rate: u32,
    /// False: the board is off or out of range.
    pub on: bool,
    /// The paired remote.
    pub remote: Option<Mac>,
    pub pairing: Pairing,
    pub input: Option<Input>,
    pub inputs: u64,
    last_activity: Option<i64>,
    next_run: i64,
    last_broadcast: i64,
    pairing_started: i64,
    completions: u8,
    accepted: bool,
}
impl Receiver {
    pub fn new(mac: Mac, channel: u8) -> Self {
        Receiver {
            mac,
            channel,
            secret: -1,
            vehicle: 1,
            telemetry: Telemetry::default(),
            lights: Some([LIGHTS_READY, 80, 30, 20, 100]),
            lock: Some(0),
            bms: Bms::new(20, 3.9, 0.04),
            rate: 30,
            on: true,
            remote: None,
            pairing: Pairing::Idle,
            input: None,
            inputs: 0,
            last_activity: None,
            next_run: 0,
            last_broadcast: i64::MIN / 2,
            pairing_started: 0,
            completions: 0,
            accepted: false,
        }
    }
    /// `(pubmote-pair code)`: starts to look for a remote.
    pub fn pair(&mut self, secret: i32, now: i64) {
        (self.secret, self.pairing, self.pairing_started) = (secret, Pairing::Initiated, now);
    }
    /// `(pubmote-pair -1)` and `(pubmote-pair -2)`.
    pub fn finish_pairing(&mut self, accept: bool) {
        (self.pairing, self.accepted, self.completions) = (Pairing::Idle, accept, 3);
    }
    /// `pubmote-connected`
    pub fn connected(&self, now: i64) -> bool {
        self.last_activity.is_some_and(|at| now - at < ACTIVITY_MS)
    }
    fn packet(to: Mac, payload: &[u8]) -> Packet {
        Packet { to, data: [&[MAGIC], payload].concat() }
    }
    fn bond(&self, to: Mac) -> Packet {
        let mut payload = vec![COMMAND_PAIR_BOND];
        payload.extend(self.secret.to_be_bytes());
        Self::packet(to, &payload)
    }
    /// `pubmote-rx` and `pubmote-ble-rx`. Time is in milliseconds.
    pub fn receive(&mut self, from: Mac, data: &[u8], now: i64) -> Option<Packet> {
        let [MAGIC, payload @ ..] = data else { return None };
        let command = *payload.first()?;
        if !self.on {
            return None;
        }
        let ours = self.pairing == Pairing::Idle
            && self.remote == Some(from)
            && payload.get(1..5).is_some_and(|secret| secret == self.secret.to_le_bytes());
        if !ours {
            let again = self.pairing == Pairing::Bonding && self.remote == Some(from);
            if command != COMMAND_PAIR_BOND || !(self.pairing == Pairing::Initiated || again) {
                return None;
            }
            (self.remote, self.pairing) = (Some(from), Pairing::Bonding);
            return Some(self.bond(from));
        }
        match command {
            COMMAND_VERSION if payload.len() == 8 => self.last_activity = Some(now),
            COMMAND_RECEIVER_VERSION => {
                self.last_activity = Some(now);
                let mut reply = vec![COMMAND_RECEIVER_VERSION];
                reply.extend(self.secret.to_be_bytes());
                reply.extend(API_VERSION.to_le_bytes());
                reply.push(self.vehicle);
                return Some(Self::packet(from, &reply));
            }
            COMMAND_SET_LIGHTS if payload.len() == 11 => {
                let lights = self.lights.as_mut()?;
                let [sequence, mask, values, riding, idle, status] = payload[5..] else { return None };
                lights[0] = lights[0] & !(mask & 3) | values & mask & 3;
                if mask & 4 != 0 {
                    lights[1] = riding;
                }
                if mask & 8 != 0 {
                    lights[2] = idle;
                }
                if mask & 16 != 0 {
                    lights[3] = status;
                }
                let reply = [&[COMMAND_LIGHTS], &self.secret.to_be_bytes()[..], &[sequence], &lights[..]].concat();
                return Some(Self::packet(from, &reply));
            }
            COMMAND_SET_LOCK if payload.len() == 7 => {
                let lock = self.lock.as_mut()?;
                match payload[6] {
                    1 if *lock == 0 => *lock = 1,
                    2 if *lock != 6 => *lock = 0,
                    3 if matches!(*lock, 1..=3 | 7) => *lock = 1,
                    _ => {}
                }
                let reply = [&[COMMAND_LOCK], &self.secret.to_be_bytes()[..], &[payload[5], *lock]].concat();
                return Some(Self::packet(from, &reply));
            }
            COMMAND_GET_BMS if payload.len() == 6 => {
                let secret = self.secret.to_be_bytes();
                let reply = match payload[5] {
                    255 => [&[COMMAND_BMS_SUMMARY], &secret[..], &self.bms.summary(self.telemetry.battery)].concat(),
                    from => [&[COMMAND_BMS_CELLS], &secret[..], &[from], &self.bms.part(from.into())].concat(),
                };
                return Some(Self::packet(from, &reply));
            }
            COMMAND_INPUT if payload.len() == 17 => {
                self.last_activity = Some(now);
                let axis = |at: usize| f32::from_le_bytes(payload[at..at + 4].try_into().unwrap());
                self.input = Some(Input {
                    y: axis(5),
                    x: axis(9),
                    c: payload[13] != 0,
                    z: payload[14] != 0,
                    reversed: payload[15] != 0,
                });
                self.inputs += 1;
            }
            _ => {}
        }
        None
    }
    /// `pubmote-loop`: call it every few milliseconds.
    pub fn run(&mut self, now: i64) -> Vec<Packet> {
        let mut out = Vec::new();
        if !self.on || now < self.next_run {
            return out;
        }
        // Like the Lisp loop, a late round does not cause two quick ones.
        let period = 1000 / self.rate.max(1) as i64;
        self.next_run = if now - self.next_run > period { now } else { self.next_run } + period;
        if self.completions > 0 {
            self.completions -= 1;
            if let Some(remote) = self.remote {
                out.push(Self::packet(remote, &[COMMAND_PAIR_COMPLETE, self.accepted as u8]));
            }
            if self.completions == 0 && !self.accepted && self.pairing == Pairing::Idle {
                self.remote = None;
            }
        }
        if self.pairing != Pairing::Idle && now - self.pairing_started > PAIRING_TIMEOUT_MS {
            self.finish_pairing(false);
        }
        match self.pairing {
            Pairing::Initiated => {
                self.last_activity = Some(now);
                if now - self.last_broadcast > 50 {
                    self.last_broadcast = now;
                    let payload = [&[COMMAND_PAIR_INIT], &self.mac[..], &[self.channel]].concat();
                    out.push(Self::packet(BROADCAST, &payload));
                }
            }
            Pairing::Bonding => self.last_activity = Some(now),
            Pairing::Idle => {
                if let Some(remote) = self.remote.filter(|_| self.connected(now)) {
                    out.push(Self::packet(remote, &self.core_data()));
                }
            }
        }
        out
    }
    /// `pubmote-serialize-telemetry`
    fn core_data(&self) -> [u8; 34] {
        let t = &self.telemetry;
        let tenths = |value: f32| ((value * 10.0).floor() as i16).to_be_bytes();
        let percent = |value: f32| (value.clamp(-1.0, 1.0) * 100.0) as i8 as u8;
        let mut data = [0; 34];
        data[0] = COMMAND_CORE_DATA;
        data[1..5].copy_from_slice(&self.secret.to_be_bytes());
        data[5] = t.fault;
        data[6..8].copy_from_slice(&tenths(t.pitch));
        data[8..10].copy_from_slice(&tenths(t.roll));
        data[10] = t.state;
        data[11] = t.switch_state;
        data[12..14].copy_from_slice(&tenths(t.voltage));
        data[14..16].copy_from_slice(&t.rpm.to_be_bytes());
        data[16..18].copy_from_slice(&tenths(t.speed));
        data[18..20].copy_from_slice(&tenths(t.current));
        data[20] = ((t.duty.abs() + 0.5) * 100.0) as u8;
        data[21] = percent(t.phase_utilization);
        data[22] = percent(t.battery_utilization);
        data[23..27].copy_from_slice(&t.distance.to_le_bytes());
        data[27] = (t.controller_temperature * 2.0) as u8;
        data[28] = (t.motor_temperature * 2.0) as u8;
        data[29..33].copy_from_slice(&t.odometer.to_be_bytes());
        data[33] = (t.battery * 200.0) as u8;
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const REMOTE: Mac = [2, 0, 0, 0, 0, 1];
    const BOARD: Mac = [2, 0, 0, 0, 0, 2];

    fn input(secret: i32) -> Vec<u8> {
        let mut data = vec![MAGIC, COMMAND_INPUT];
        data.extend(secret.to_le_bytes());
        data.extend(0.5f32.to_le_bytes());
        data.extend((-1.0f32).to_le_bytes());
        data.extend([1, 0, 1, 0]);
        data
    }
    fn paired() -> Receiver {
        let mut receiver = Receiver::new(BOARD, 6);
        (receiver.remote, receiver.secret) = (Some(REMOTE), 1234);
        receiver
    }

    #[test]
    fn pairing_goes_from_broadcast_to_complete() {
        let mut receiver = Receiver::new(BOARD, 6);
        assert_eq!(receiver.receive(REMOTE, &[MAGIC, COMMAND_PAIR_BOND], 0), None);
        receiver.pair(0x0102_0304, 0);
        let init = Packet { to: BROADCAST, data: vec![MAGIC, 10, 2, 0, 0, 0, 0, 2, 6] };
        assert_eq!(receiver.run(0), [init]);
        assert_eq!(receiver.run(33), []); // at most one in 50 ms
        assert_eq!(receiver.run(66).len(), 1);
        let bond = Packet { to: REMOTE, data: vec![MAGIC, 11, 1, 2, 3, 4] };
        assert_eq!(receiver.receive(REMOTE, &[MAGIC, COMMAND_PAIR_BOND], 70), Some(bond.clone()));
        // The remote may ask again, but another remote gets no answer now.
        assert_eq!(receiver.receive(REMOTE, &[MAGIC, COMMAND_PAIR_BOND], 80), Some(bond));
        assert_eq!(receiver.receive([9; 6], &[MAGIC, COMMAND_PAIR_BOND], 80), None);
        receiver.finish_pairing(true);
        let complete = Packet { to: REMOTE, data: vec![MAGIC, 12, 1] };
        for now in [100, 133, 166] {
            assert_eq!(receiver.run(now)[0], complete);
        }
        assert!(receiver.run(200).iter().all(|p| p.data[1] == COMMAND_CORE_DATA));
        assert_eq!(receiver.remote, Some(REMOTE));
    }
    #[test]
    fn pairing_is_given_up_after_a_minute() {
        let mut receiver = Receiver::new(BOARD, 6);
        receiver.pair(1, 0);
        receiver.receive(REMOTE, &[MAGIC, COMMAND_PAIR_BOND], 10);
        receiver.run(60_001);
        for now in [60_040, 60_080, 60_120] {
            assert_eq!(receiver.run(now), [Packet { to: REMOTE, data: vec![MAGIC, 12, 0] }]);
        }
        assert_eq!((receiver.pairing, receiver.remote), (Pairing::Idle, None));
    }
    #[test]
    fn telemetry_follows_the_input() {
        let mut receiver = paired();
        assert_eq!(receiver.run(0), []);
        assert_eq!(receiver.receive(REMOTE, &input(4321), 10), None);
        assert_eq!((receiver.input, receiver.connected(10)), (None, false));
        receiver.receive(REMOTE, &input(1234), 10);
        assert_eq!(receiver.input, Some(Input { y: 0.5, x: -1.0, c: true, z: false, reversed: true }));
        let sent = (0..100).filter(|i| !receiver.run(20 + i * 10).is_empty()).count();
        assert_eq!(sent, 30); // 30 a second, until a second has passed
        assert_eq!(receiver.run(1100), []);
        receiver.on = false;
        receiver.receive(REMOTE, &input(1234), 1200);
        assert!(!receiver.connected(1200));
    }
    #[test]
    fn telemetry_has_the_layout_of_the_lisp_code() {
        let mut receiver = paired();
        receiver.telemetry = Telemetry {
            fault: 3,
            pitch: -1.5,
            roll: 2.0,
            voltage: 75.5,
            rpm: -300,
            speed: 8.0,
            current: -4.0,
            duty: -0.25,
            phase_utilization: -0.5,
            battery_utilization: 2.0,
            distance: 1.0,
            controller_temperature: 35.5,
            motor_temperature: 41.0,
            odometer: 0x0102_0304,
            battery: 0.5,
            ..Telemetry::default()
        };
        receiver.receive(REMOTE, &input(1234), 0);
        let expected = [
            169, 100, 0, 0, 0x04, 0xD2, 3, 0xFF, 0xF1, 0, 20, 1, 2, 0x02, 0xF3, 0xFE, 0xD4, 0, 80, 0xFF, 0xD8, 75,
            0xCE, 100, 0, 0, 0x80, 0x3F, 71, 82, 1, 2, 3, 4, 100,
        ];
        assert_eq!(receiver.run(0)[0].data, expected);
    }
    #[test]
    fn lights_are_changed_and_reported() {
        let request = |rest: [u8; 6]| [&[MAGIC, COMMAND_SET_LIGHTS], &1234i32.to_le_bytes()[..], &rest].concat();
        let reply =
            |rest: [u8; 6]| Some(Packet { to: REMOTE, data: [&[169, 101, 0, 0, 0x04, 0xD2][..], &rest].concat() });
        let mut receiver = paired();
        assert_eq!(receiver.receive(REMOTE, &request([7, 0, 0, 0, 0, 0]), 0), reply([7, 45, 80, 30, 20, 100]));
        assert_eq!(
            receiver.receive(REMOTE, &request([8, 1 | 2 | 8 | 16, 2, 5, 20, 40]), 0),
            reply([8, 46, 80, 20, 40, 100])
        );
        receiver.lights = None;
        assert_eq!(receiver.receive(REMOTE, &request([9, 0, 0, 0, 0, 0]), 0), None);
    }
    #[test]
    fn lock_is_changed_and_reported() {
        let request = |rest: [u8; 2]| [&[MAGIC, COMMAND_SET_LOCK], &1234i32.to_le_bytes()[..], &rest].concat();
        let reply =
            |rest: [u8; 2]| Some(Packet { to: REMOTE, data: [&[169, 104, 0, 0, 0x04, 0xD2][..], &rest].concat() });
        let mut receiver = paired();
        for (action, state) in [(0, 0), (1, 1), (0, 1), (2, 0)] {
            assert_eq!(receiver.receive(REMOTE, &request([7, action]), 0), reply([7, state]));
        }
        receiver.lock = Some(3);
        assert_eq!(receiver.receive(REMOTE, &request([8, 3]), 0), reply([8, 1]));
        receiver.lock = Some(6);
        assert_eq!(receiver.receive(REMOTE, &request([8, 1]), 0), reply([8, 6]));
        receiver.lock = None;
        assert_eq!(receiver.receive(REMOTE, &request([9, 0]), 0), None);
    }
    #[test]
    fn bms_is_reported_in_parts() {
        let request = |from: u8| [&[MAGIC, COMMAND_GET_BMS], &1234i32.to_le_bytes()[..], &[from]].concat();
        let mut receiver = paired();
        (receiver.bms, receiver.telemetry.battery) = (Bms::new(50, 4.2, 0.1), 0.5);
        let mut data = |from| receiver.receive(REMOTE, &request(from), 0).unwrap().data;
        let summary = [50, 69, 50, 0x52, 0x08, 0, 32, 0x10, 0x36, 0x10, 0x9A, 31, 28];
        assert_eq!(data(255), [&[169, 102, 0, 0, 0x04, 0xD2][..], &summary].concat());
        assert_eq!([0, 24, 48, 50].map(|from| data(from).len()), [55, 55, 11, 7]);
        assert_eq!(data(48), [169, 103, 0, 0, 0x04, 0xD2, 48, 0x10, 0x86, 0x10, 0x94]);
    }
    #[test]
    fn version_request_is_answered() {
        let request = [&[MAGIC, COMMAND_RECEIVER_VERSION], &1234i32.to_le_bytes()[..]].concat();
        let reply = Packet { to: REMOTE, data: vec![169, 5, 0, 0, 0x04, 0xD2, 2, 0, 1] };
        assert_eq!(paired().receive(REMOTE, &request, 0), Some(reply));
        assert_eq!(paired().receive([9; 6], &request, 0), None);
    }
}
