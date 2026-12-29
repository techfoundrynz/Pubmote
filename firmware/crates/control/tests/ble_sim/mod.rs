//! A Bluetooth controller with a VESC Express in range, at the level of HCI packets.
#![allow(dead_code)] // not every test uses all of it
use pm_control::comms::{self, *};
use pm_hal::{
    fake::{self, ble_port, exec::run_for_ms},
    time::now_ms,
};
use pm_settings::types::Mac;
use std::sync::{Mutex, MutexGuard};

pub const BOARD: Mac = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
pub const HANDLE: u16 = 0x40;
/// Values of the characteristics.
pub const WRITE: u16 = 13;
pub const NOTIFY: u16 = 15;

/// Commands.
pub const RESET: u16 = 0x0c03;
pub const DISCONNECT: u16 = 0x0406;
pub const SCAN_PARAMS: u16 = 0x200b;
pub const SCAN_ENABLE: u16 = 0x200c;
pub const CONNECT: u16 = 0x200d;
pub const CANCEL: u16 = 0x200e;
pub const UPDATE: u16 = 0x2013;
pub const FEATURES: u16 = 0x2016;
/// The replies to a request of the board for other connection parameters.
pub const ACCEPT_PARAMS: u16 = 0x2020;
pub const REFUSE_PARAMS: u16 = 0x2021;
pub const DATA_LENGTH: u16 = 0x2022;
pub const VERSION: u16 = 0x041d;
pub const RSSI: u16 = 0x1405;

pub struct Sim {
    pub commands: Vec<(u16, Vec<u8>)>,
    /// ATT packets from the remote.
    pub att: Vec<Vec<u8>>,
    /// L2CAP signalling packets from the remote.
    pub signals: Vec<Vec<u8>>,
    /// Contents of the writes without response.
    pub writes: Vec<Vec<u8>>,
    pub connected: bool,
    /// When the last link ended.
    ended_at: i64,
    pub connecting: bool,
    /// The board answers a connect call.
    pub in_range: bool,
    pub connect_status: u8,
    address_type: u8,
    /// This link ends with reason 0x3e before the first answer.
    pub never_established: bool,
    /// The controller reports sent packets as done.
    pub completes: bool,
    pub uncompleted: u16,
    /// Buffers of the controller.
    pub buffers: u8,
    pub rssi: Option<i8>,
    pub has_service: bool,
    pub has_notify: bool,
    pub has_write: bool,
    /// The answer to an ATT request with this opcode is error 0x0e.
    pub att_error: Option<u8>,
    /// Ends the link instead of answering the n-th packet from the remote after the connection.
    pub cut_at: Option<u32>,
    pub packets: u32,
    /// The board answers nothing from the n-th packet on.
    pub silent_at: Option<u32>,
    /// Seed of the board that answers with nonsense.
    pub malicious: Option<u32>,
    /// Commands wait here instead of being answered.
    pub held: Option<Vec<(u16, Vec<u8>)>>,
}
impl Sim {
    const fn new() -> Self {
        Sim {
            commands: Vec::new(),
            att: Vec::new(),
            signals: Vec::new(),
            writes: Vec::new(),
            connected: false,
            ended_at: 0,
            connecting: false,
            in_range: true,
            connect_status: 0,
            address_type: 0,
            never_established: false,
            completes: true,
            uncompleted: 0,
            buffers: 8,
            rssi: Some(-40),
            has_service: true,
            has_notify: true,
            has_write: true,
            att_error: None,
            cut_at: None,
            packets: 0,
            silent_at: None,
            malicious: None,
            held: None,
        }
    }
    pub fn count(&self, command: u16) -> usize {
        self.commands.iter().filter(|c| c.0 == command).count()
    }
    fn complete(&self, op: u16, data: &[u8]) {
        event(0x0e, &[&[1, op as u8, (op >> 8) as u8, 0], data].concat());
    }
    fn status(&self, op: u16, status: u8) {
        event(0x0f, &[status, 1, op as u8, (op >> 8) as u8]);
    }
    /// Counts a packet over the air. Returns false if nothing comes back.
    fn on_air(&mut self) -> bool {
        self.packets += 1;
        if self.cut_at == Some(self.packets) {
            self.cut(0x08);
        }
        self.connected && self.silent_at.is_none_or(|n| self.packets < n)
    }
    /// The link ends.
    pub fn cut(&mut self, reason: u8) {
        if core::mem::take(&mut self.connected) {
            self.uncompleted = 0;
            self.ended_at = now_ms();
            event(0x05, &[0, HANDLE as u8, 0, reason]);
        }
    }
    pub fn accept(&mut self) {
        self.connecting = false;
        self.connected = self.connect_status == 0;
        self.packets = 0;
        let mut data = vec![0x01, self.connect_status, HANDLE as u8, 0, 0, self.address_type];
        data.extend(BOARD);
        data.extend([40, 0, 0, 0, 0, 1, 0]); // 50 ms, latency 0, 2560 ms
        event(0x3e, &data);
    }
    /// The board asks for other connection parameters: shortest and longest interval, latency and timeout. A board
    /// that supports the link layer request uses it instead of a signalling packet.
    pub fn request_params(&mut self, params: [u16; 4]) {
        let mut data = vec![0x06, HANDLE as u8, 0];
        data.extend(params.iter().flat_map(|p| p.to_le_bytes()));
        event(0x3e, &data);
    }
    /// Answers the held commands.
    pub fn release(&mut self) {
        for (op, data) in self.held.take().unwrap_or_default() {
            self.command(op, &data);
        }
    }
    fn command(&mut self, op: u16, data: &[u8]) {
        if let Some(held) = &mut self.held {
            return held.push((op, data.to_vec()));
        }
        self.commands.push((op, data.to_vec()));
        let handle = HANDLE.to_le_bytes();
        match op {
            0x1009 => self.complete(op, &[1, 2, 3, 4, 5, 6]),
            0x2002 => self.complete(op, &[251, 0, self.buffers]),
            0x200f => self.complete(op, &[4]),
            CONNECT => {
                self.status(op, 0);
                self.connecting = true;
                self.address_type = data[5];
                if self.in_range {
                    self.accept();
                }
            }
            CANCEL if self.connecting => {
                self.complete(op, &[]);
                self.connecting = false;
                let mut data = vec![0x01, 0x02];
                data.extend([0; 17]);
                event(0x3e, &data);
            }
            CANCEL => event(0x0e, &[1, op as u8, (op >> 8) as u8, 0x0c]),
            DISCONNECT if !self.connected => self.status(op, 0x02),
            DISCONNECT => {
                self.status(op, 0);
                self.cut(0x16);
            }
            FEATURES => {
                self.status(op, 0);
                if self.never_established {
                    self.cut(0x3e);
                } else if self.on_air() {
                    event(0x3e, &[&[4, 0], &handle[..], &[0; 8]].concat());
                }
            }
            VERSION => {
                self.status(op, 0);
                if self.on_air() {
                    event(0x0c, &[&[0], &handle[..], &[9, 1, 0, 2, 0]].concat());
                }
            }
            UPDATE => {
                self.status(op, 0);
                if self.on_air() {
                    event(0x3e, &[&[3, 0], &handle[..], &[24, 0, 0, 0, 0x90, 1]].concat());
                }
            }
            DATA_LENGTH | ACCEPT_PARAMS | REFUSE_PARAMS => self.complete(op, &handle),
            RSSI => {
                if let Some(rssi) = self.rssi {
                    self.complete(op, &[handle[0], handle[1], rssi as u8]);
                }
            }
            _ => self.complete(op, &[]),
        }
    }
    fn data(&mut self, packet: &[u8]) {
        if !self.connected {
            // The host may not have read the end of the link yet.
            assert!(now_ms() - self.ended_at <= 1, "data without a link");
            return;
        }
        assert_eq!(packet[4..6], ((packet.len() - 8) as u16).to_le_bytes(), "a whole packet");
        self.uncompleted += 1;
        assert!(self.uncompleted <= self.buffers as u16, "more packets than buffers");
        let is_att = packet[6..8] == [4, 0];
        let att = packet[8..].to_vec();
        if is_att {
            self.att.push(att.clone());
        }
        if self.completes {
            self.complete_all();
        }
        let answers = self.on_air();
        if !is_att {
            // The answers to requests for connection parameters and to unknown requests.
            assert_eq!(packet[6..8], [5, 0], "only ATT and signalling");
            self.signals.push(att);
            return;
        }
        if att[0] == 0x52 {
            assert_eq!(att[1..3], WRITE.to_le_bytes());
            self.writes.push(att[3..].to_vec());
        } else if answers {
            self.answer(&att);
        }
    }
    pub fn complete_all(&mut self) {
        let count = core::mem::take(&mut self.uncompleted) as u8;
        if count > 0 && self.connected {
            event(0x13, &[1, HANDLE as u8, 0, count, 0]);
        }
    }
    /// The attribute table: the service from 11 to 16.
    fn answer(&mut self, att: &[u8]) {
        if att[0] & 1 != 0 || att[0] == 0x1e {
            return; // an answer to one of our packets
        }
        let not_found = [0x01, att[0], att[1], att[2], 0x0a];
        if let Some(seed) = &mut self.malicious
            && random(seed) % 3 == 0
        {
            return notify(&nonsense(seed, att[0]));
        }
        let from = att.get(1..3).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        if self.att_error == Some(att[0]) {
            return notify(&[0x01, att[0], att[1], att[2], 0x0e]);
        }
        match att[0] {
            0x06 if self.has_service && from <= 11 => notify(&[0x07, 11, 0, 16, 0]),
            0x08 if from <= 12 && self.has_write => notify(&characteristic(12, 0x0c, WRITE, 2)),
            0x08 if from <= 14 && self.has_notify => notify(&characteristic(14, 0x10, NOTIFY, 3)),
            0x04 if from == 16 => notify(&[0x05, 1, 16, 0, 0x02, 0x29]),
            0x12 => {
                assert_eq!(att, [0x12, 16, 0, 1, 0], "switches the notifications on");
                notify(&[0x13]);
            }
            0x06 | 0x08 | 0x04 => notify(&not_found),
            other => panic!("unexpected request {other:#x}"),
        }
    }
}
/// xorshift32
pub fn random(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}
/// Random bytes, often with extreme values.
pub fn random_bytes(seed: &mut u32, max: usize) -> Vec<u8> {
    let len = random(seed) as usize % (max + 1);
    (0..len)
        .map(|_| match random(seed) % 4 {
            0 => 0,
            1 => 0xff,
            2 => random(seed) as u8 % 20,
            _ => random(seed) as u8,
        })
        .collect()
}
/// An answer to `request` with random content. Often of the right kind and length.
fn nonsense(seed: &mut u32, request: u8) -> Vec<u8> {
    let mut data = random_bytes(seed, 60);
    data.insert(0, if random(seed) % 4 == 0 { random(seed) as u8 } else { request + 1 });
    if request == 0x08 && random(seed) % 2 == 0 {
        data.resize(23, 1);
        data[1] = if random(seed) % 2 == 0 { 21 } else { 7 };
    }
    data
}
fn characteristic(at: u16, props: u8, value: u16, id: u8) -> Vec<u8> {
    let uuid = [0x9e, 0xca, 0xdc, 0x24, 0x0e, 0xe5, 0xa9, 0xe0, 0x93, 0xf3, 0xa3, 0xb5, id, 0x00, 0x40, 0x6e];
    [&[0x09, 21, at as u8, 0, props, value as u8, 0], &uuid[..]].concat()
}
pub fn event(code: u8, data: &[u8]) {
    ble_port::push(&[&[4, code, data.len() as u8], data].concat());
}
/// Sends an ATT packet to the remote.
pub fn notify(att: &[u8]) {
    let length = att.len() as u16;
    let [acl, l2cap] = [(length + 4).to_le_bytes(), length.to_le_bytes()];
    ble_port::push(&[&[2, HANDLE as u8, 0x20, acl[0], acl[1], l2cap[0], l2cap[1], 4, 0], att].concat());
}
/// A notification of the board.
pub fn board_sends(data: &[u8]) {
    notify(&[&[0x1b, NOTIFY as u8, 0], data].concat());
}
/// An advertising report. `kind` 4 is a scan response.
pub fn advertise(mac: &Mac, address_type: u8, kind: u8, rssi: i8, data: &[u8]) {
    let head = [2, 1, kind, address_type];
    event(0x3e, &[&head[..], mac, &[data.len() as u8], data, &[rssi as u8]].concat());
}

static SIM: Mutex<Sim> = Mutex::new(Sim::new());
pub fn sim() -> MutexGuard<'static, Sim> {
    SIM.lock().unwrap_or_else(|e| e.into_inner())
}
fn on_send(packet: &[u8]) {
    match packet[0] {
        1 => sim().command(u16::from_le_bytes([packet[1], packet[2]]), &packet[4..]),
        2 => sim().data(&packet[1..]),
        kind => panic!("packet of kind {kind}"),
    }
}

/// What the driver told `comms`.
pub static SENT: Mutex<Vec<bool>> = Mutex::new(Vec::new());
/// Sender, data, kind and signal strength.
type Received = (Mac, Vec<u8>, u8, i32);
pub static RECEIVED: Mutex<Vec<Received>> = Mutex::new(Vec::new());
pub static FOUND: Mutex<Vec<(Mac, String, i32)>> = Mutex::new(Vec::new());
pub fn take<T>(list: &Mutex<Vec<T>>) -> Vec<T> {
    core::mem::take(&mut *list.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Connects a new simulated controller.
pub fn attach() {
    comms::fake::reset();
    *sim() = Sim::new();
    ble_port::state().on_send = Some(on_send);
}
/// Resets everything and selects BLE. Keep the guard.
pub fn setup() -> pm_hal::fake::Guard {
    let guard = fake::start();
    take(&SENT);
    take(&RECEIVED);
    take(&FOUND);
    attach();
    fake::exec::block_on(comms_select_driver(CommsType::Ble)).unwrap();
    comms_register_send_cb(Some(|_, ok| SENT.lock().unwrap().push(ok))).unwrap();
    comms_register_recv_cb(Some(|mac, data, kind, rssi| {
        RECEIVED.lock().unwrap().push((*mac, data.to_vec(), kind, rssi));
    }))
    .unwrap();
    guard
}
pub fn start() {
    if let Err(error) = fake::exec::block_on(comms_init()) {
        panic!("{error}: {:#?}", fake::log::lines());
    }
    run_for_ms(10);
}
pub fn stop() {
    fake::exec::block_on(comms_deinit()).unwrap();
}
/// Starts, connects and finds the service.
pub fn connect() {
    start();
    comms_connect_peer(&BOARD, 0x80).unwrap();
    run_for_ms(20);
    assert!(ble_is_connected());
}
pub fn logged(text: &str) -> usize {
    fake::log::lines().iter().filter(|l| l.contains(text)).count()
}
