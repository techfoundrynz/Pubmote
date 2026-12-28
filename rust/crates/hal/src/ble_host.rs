//! A small Bluetooth LE central: HCI, L2CAP, ATT and the GATT client, for one
//! connection. On the device this is `pm_hal::ble`.
//!
//! It follows ESP-IDF's NimBLE host, because `comms_ble` was written for it:
//! same functions, status codes, event order, timeouts and HCI parameters. It has
//! only what `comms_ble` uses. The HCI packets go through [`port`](Port), so the
//! host tests run this code against a simulated controller.
//!
//! One task, started with [`start`], reads all packets and calls all callbacks.
//! The functions work on any task, also in a callback. Only the state lock is
//! taken by [`write_no_rsp`]: a slow HCI command never delays it.
use crate::{
    EspResult, FOREVER,
    backend::ble_port::PORT,
    sync::{Critical, Mutex, MutexGuard, Semaphore},
    task::{self, TaskConfig, TaskHandle},
    time::now_ms,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// Status codes of NimBLE (`BLE_HS_E*`). ATT errors are `ATT_BASE + code`, HCI
/// errors `HCI_BASE + code`.
pub mod err {
    pub const EALREADY: i32 = 2;
    pub const EINVAL: i32 = 3;
    pub const ENOMEM: i32 = 6;
    pub const ENOTCONN: i32 = 7;
    pub const EAPP: i32 = 9;
    pub const EBADDATA: i32 = 10;
    pub const ECONTROLLER: i32 = 12;
    pub const ETIMEOUT: i32 = 13;
    pub const EDONE: i32 = 14;
    pub const EBUSY: i32 = 15;
    pub const ETIMEOUT_HCI: i32 = 19;
    pub const ENOADDR: i32 = 21;
    pub const EDISABLED: i32 = 30;
    pub const ATT_BASE: i32 = 0x100;
    pub const HCI_BASE: i32 = 0x200;
}
use err::*;

/// `Err` holds a code from [`err`].
pub type Status<T = ()> = Result<T, i32>;

pub const CONN_HANDLE_NONE: u16 = 0xffff;
/// Disconnect reason "remote user terminated connection".
pub const REM_USER_CONN_TERM: u8 = 0x13;
pub const ADDR_PUBLIC: u8 = 0;
pub const ADDR_RANDOM: u8 = 1;

/// A device address, lowest byte first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Addr {
    pub kind: u8,
    pub val: [u8; 6],
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ConnDesc {
    pub peer: Addr,
    /// 1.25 ms units.
    pub itvl: u16,
    pub latency: u16,
    /// 10 ms units.
    pub supervision_timeout: u16,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UpdParams {
    /// 1.25 ms units.
    pub itvl_min: u16,
    pub itvl_max: u16,
    pub latency: u16,
    /// 10 ms units.
    pub supervision_timeout: u16,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Svc {
    pub start_handle: u16,
    pub end_handle: u16,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chr {
    pub val_handle: u16,
    /// Lowest byte first. `None` for a 16-bit UUID.
    pub uuid128: Option<[u8; 16]>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GapEvent<'a> {
    Disc { addr: Addr, rssi: i8, data: &'a [u8] },
    DiscComplete,
    Connect { status: i32, conn: u16 },
    Disconnect { conn: u16, reason: i32 },
    NotifyRx { conn: u16, attr: u16, data: &'a [u8] },
    Mtu { conn: u16, value: u16 },
    ConnUpdate { conn: u16, status: i32 },
}
/// All of them run on the host task.
#[derive(Clone, Copy)]
pub struct Config {
    /// The controller is ready for use.
    pub sync: fn(),
    /// The controller failed and starts again. `sync` follows.
    pub reset: fn(i32),
    pub gap: fn(&GapEvent),
}
/// Connection, status and the argument of the request. `Ok(Some(..))` comes once
/// per result. The last call is `Err(EDONE)` or an error.
pub type SvcCb = fn(u16, Status<Svc>, u32);
pub type ChrCb = fn(u16, Status<Chr>, u32);
pub type WriteCb = fn(u16, Status, u32);

/// Transport of whole HCI packets with the H4 type byte in front.
pub trait Port: Sync {
    /// Starts the controller.
    fn open(&self) -> EspResult;
    /// Stops it and frees its memory.
    fn close(&self) -> EspResult;
    fn send(&self, packet: &[u8]);
    /// Waits for a packet and returns its length. 0 after the timeout or
    /// [`wake`](Port::wake).
    fn recv(&self, buf: &mut [u8], timeout_ms: u32) -> usize;
    fn wake(&self);
}

const HCI_CMD: u8 = 1;
const HCI_ACL: u8 = 2;
const HCI_EVT: u8 = 4;
/// Longest packet from the controller: an event or a 255-byte ACL packet.
const MAX_PACKET: usize = 260;
const CMD_TIMEOUT_MS: u32 = 2000;
const SYNC_RETRY_MS: u32 = 100;
const CANCEL_RETRY_MS: i64 = 100;
const ATT_TIMEOUT_MS: i64 = 30_000;
const UPDATE_TIMEOUT_MS: i64 = 40_000;
const STOP_TIMEOUT_MS: u32 = 2000;
const MAX_REATTEMPTS: u8 = 3;
const PREFERRED_MTU: u16 = 256;
const DEFAULT_MTU: u16 = 23;
const MAX_PROCS: usize = 4;
/// Writes that wait for the controller. NimBLE has the same limit: 12 small
/// buffers, 2 for each write. More would only make the control input older.
const MAX_QUEUED_WRITES: usize = 6;
const CONN_ESTABLISHMENT: u8 = 0x3e;
const CID_ATT: u16 = 4;
const CID_SIGNALING: u16 = 5;
const CID_SECURITY: u16 = 6;

mod op {
    pub const DISCONNECT: u16 = 0x0406;
    pub const READ_REMOTE_VERSION: u16 = 0x041d;
    pub const SET_EVENT_MASK: u16 = 0x0c01;
    pub const RESET: u16 = 0x0c03;
    pub const READ_BD_ADDR: u16 = 0x1009;
    pub const READ_RSSI: u16 = 0x1405;
    pub const LE_SET_EVENT_MASK: u16 = 0x2001;
    pub const LE_READ_BUFFER_SIZE: u16 = 0x2002;
    pub const LE_SET_SCAN_PARAMS: u16 = 0x200b;
    pub const LE_SET_SCAN_ENABLE: u16 = 0x200c;
    pub const LE_CREATE_CONN: u16 = 0x200d;
    pub const LE_CREATE_CONN_CANCEL: u16 = 0x200e;
    pub const LE_CONN_UPDATE: u16 = 0x2013;
    pub const LE_READ_REMOTE_FEATURES: u16 = 0x2016;
    pub const LE_CONN_PARAM_REPLY: u16 = 0x2020;
    pub const LE_SET_DATA_LENGTH: u16 = 0x2022;
}

struct Conn {
    handle: u16,
    desc: ConnDesc,
    mtu: u16,
    /// ACL packets that the controller still holds.
    outstanding: u16,
    terminating: bool,
    /// End of a running parameter update.
    update_until: Option<i64>,
    /// Received part of an L2CAP packet, with its header.
    rx: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq)]
enum Master {
    Idle,
    Discovering,
    Connecting { cancelled: bool, until: Option<i64> },
}
enum Kind {
    Svc { uuid: [u8; 16], prev: u16, cb: SvcCb },
    Chrs { prev: u16, end: u16, cb: ChrCb },
    Write { attr: u16, data: Vec<u8>, cb: WriteCb },
}
/// A GATT procedure. The first one in the list has the outstanding request: ATT
/// allows only one at a time.
struct Proc {
    kind: Kind,
    arg: u32,
    /// Time limit of the request, once it is sent.
    until: Option<i64>,
}
struct Queued {
    packet: Vec<u8>,
    write: bool,
}
struct State {
    enabled: bool,
    has_public_addr: bool,
    master: Master,
    /// Address and time limit of the last connect call.
    target: (Addr, i64),
    reattempts: u8,
    conn: Option<Conn>,
    procs: VecDeque<Proc>,
    /// ACL packets without a free controller buffer.
    tx: VecDeque<Queued>,
    credits: u16,
    acl_len: usize,
    /// Why the controller must be reset.
    reset: Option<i32>,
    posted: Option<fn()>,
}
#[derive(Clone, Copy)]
struct Reply {
    status: u8,
    /// Return parameters after the status.
    data: [u8; 8],
}

static CONFIG: Critical<Option<Config>> = Critical::new(None);
static STATE: Mutex<State> = Mutex::new(State {
    enabled: false,
    has_public_addr: false,
    master: Master::Idle,
    target: (Addr { kind: 0, val: [0; 6] }, 0),
    reattempts: 0,
    conn: None,
    procs: VecDeque::new(),
    tx: VecDeque::new(),
    credits: 0,
    acl_len: 27,
    reset: None,
    posted: None,
});
static HOST_TASK: Mutex<Option<TaskHandle>> = Mutex::new(None);
static EXIT: AtomicBool = AtomicBool::new(false);
static STOPPED: Semaphore = Semaphore::new();
/// Held for one HCI command and its reply.
static COMMAND: Mutex<()> = Mutex::new(());
/// Opcode of the running command (0: none) and its reply.
static PENDING: Critical<(u16, Option<Reply>)> = Critical::new((0, None));
static ACK: Semaphore = Semaphore::new();
/// Packets that arrived while the host task waited for a reply.
static DEFERRED: Mutex<VecDeque<Vec<u8>>> = Mutex::new(VecDeque::new());

fn le16(data: &[u8], at: usize) -> u16 {
    data.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}
fn gap_event(event: GapEvent) {
    if let Some(config) = CONFIG.get() {
        (config.gap)(&event);
    }
}
impl State {
    fn conn(&mut self, handle: u16) -> Status<&mut Conn> {
        self.conn.as_mut().filter(|c| c.handle == handle).ok_or(ENOTCONN)
    }
    /// Sends one L2CAP packet, in parts if it does not fit the controller.
    fn send_l2cap(&mut self, cid: u16, payload: &[&[u8]], write: bool) {
        let Some(handle) = self.conn.as_ref().map(|c| c.handle) else { return };
        let len: usize = payload.iter().map(|p| p.len()).sum();
        let mut header = [0; 4];
        header[..2].copy_from_slice(&(len as u16).to_le_bytes());
        header[2..].copy_from_slice(&cid.to_le_bytes());
        let mut bytes = header.iter().chain(payload.iter().copied().flatten()).copied();
        let mut left = len + 4;
        let mut flags = 0;
        while left > 0 {
            let part = left.min(self.acl_len);
            let mut packet = [0; 5 + 255];
            packet[0] = HCI_ACL;
            packet[1..3].copy_from_slice(&(handle | flags).to_le_bytes());
            packet[3..5].copy_from_slice(&(part as u16).to_le_bytes());
            packet[5..5 + part].iter_mut().zip(&mut bytes).for_each(|(to, from)| *to = from);
            self.send_acl(&packet[..5 + part], write);
            left -= part;
            flags = 1 << 12;
        }
    }
    fn send_acl(&mut self, packet: &[u8], write: bool) {
        if self.credits == 0 || !self.tx.is_empty() {
            self.tx.push_back(Queued { packet: packet.to_vec(), write });
            return;
        }
        self.send_acl_now(packet);
    }
    fn send_acl_now(&mut self, packet: &[u8]) {
        self.credits -= 1;
        if let Some(conn) = &mut self.conn {
            conn.outstanding += 1;
        }
        PORT.send(packet);
    }
    fn send_queued(&mut self) {
        while self.credits > 0
            && let Some(next) = self.tx.pop_front()
        {
            self.send_acl_now(&next.packet);
        }
    }
    /// Sends the request of the first procedure, if it is not out yet.
    fn send_request(&mut self) {
        let Some(mut proc) = self.procs.pop_front() else { return };
        if proc.until.is_none() {
            proc.until = Some(now_ms() + ATT_TIMEOUT_MS);
            match &proc.kind {
                Kind::Svc { uuid, prev, .. } => {
                    let start = (prev + 1).to_le_bytes();
                    // Find By Type Value: primary services with this UUID.
                    let head = [0x06, start[0], start[1], 0xff, 0xff, 0x00, 0x28];
                    self.send_l2cap(CID_ATT, &[&head, uuid], false);
                }
                Kind::Chrs { prev, end, .. } => {
                    let (start, end) = ((prev + 1).to_le_bytes(), end.to_le_bytes());
                    // Read By Type: characteristic declarations.
                    self.send_l2cap(CID_ATT, &[&[0x08, start[0], start[1], end[0], end[1], 0x03, 0x28]], false);
                }
                Kind::Write { attr, data, .. } => {
                    let attr = attr.to_le_bytes();
                    self.send_l2cap(CID_ATT, &[&[0x12, attr[0], attr[1]], data], false);
                }
            }
        }
        self.procs.push_front(proc);
    }
}
fn schedule_reset(reason: i32) {
    STATE.lock().reset.get_or_insert(reason);
    PORT.wake();
}

// HCI commands

fn on_host_task() -> bool {
    HOST_TASK.lock().as_ref().is_some_and(|task| *task == task::current())
}
/// Reads one packet while the host task waits inside a callback. Replies are
/// handled at once, everything else later.
fn pump(timeout_ms: u32) {
    let mut packet = [0; MAX_PACKET];
    let len = PORT.recv(&mut packet, timeout_ms);
    if len > 0 && !handle_reply(&packet[..len]) {
        DEFERRED.lock().push_back(packet[..len].to_vec());
    }
}
/// True if the packet is the reply to a command.
fn handle_reply(packet: &[u8]) -> bool {
    let (status, opcode, data) = match packet {
        [HCI_EVT, 0x0e, _, _, op0, op1, status, data @ ..] => (*status, u16::from_le_bytes([*op0, *op1]), data),
        [HCI_EVT, 0x0f, _, status, _, op0, op1, ..] => (*status, u16::from_le_bytes([*op0, *op1]), &[][..]),
        [HCI_EVT, 0x0e | 0x0f, ..] => return true,
        _ => return false,
    };
    let mut reply = Reply { status, data: [0; 8] };
    reply.data.iter_mut().zip(data).for_each(|(to, from)| *to = *from);
    let expected = PENDING.with(|p| {
        let expected = p.0 == opcode && opcode != 0;
        if expected {
            p.1 = Some(reply);
        }
        expected
    });
    if expected {
        ACK.give();
    }
    true
}
fn lock_command(on_host: bool) -> MutexGuard<'static, ()> {
    if !on_host {
        return COMMAND.lock();
    }
    // The other task waits for a reply that only this task can read.
    loop {
        if let Some(guard) = COMMAND.try_lock() {
            return guard;
        }
        pump(10);
    }
}
/// Sends a command and waits for its reply, 2 s at most. Without a reply the
/// controller is reset.
fn command(opcode: u16, params: &[u8]) -> Status<[u8; 8]> {
    let on_host = on_host_task();
    let _guard = lock_command(on_host);
    ACK.take(0);
    PENDING.set((opcode, None));
    let mut packet = [0; 4 + 32];
    packet[0] = HCI_CMD;
    packet[1..3].copy_from_slice(&opcode.to_le_bytes());
    packet[3] = params.len() as u8;
    packet[4..4 + params.len()].copy_from_slice(params);
    PORT.send(&packet[..4 + params.len()]);
    if on_host {
        let until = now_ms() + CMD_TIMEOUT_MS as i64;
        while PENDING.get().1.is_none() && now_ms() < until {
            pump((until - now_ms()).max(1) as u32);
        }
    } else {
        ACK.take(CMD_TIMEOUT_MS);
    }
    let reply = PENDING.with(|p| core::mem::replace(p, (0, None)).1);
    match reply {
        None => {
            schedule_reset(ETIMEOUT_HCI);
            Err(ETIMEOUT_HCI)
        }
        Some(Reply { status: 0, data }) => Ok(data),
        Some(reply) => Err(HCI_BASE + reply.status as i32),
    }
}

// Life cycle

/// `nimble_port_init`: starts the controller.
pub fn init(config: Config) -> EspResult {
    CONFIG.set(Some(config));
    PORT.open()
}
/// `nimble_port_deinit`: frees the controller. The host must be stopped.
pub fn deinit() -> EspResult {
    PORT.close()
}
/// Starts the host task. `body` must call [`run`].
pub fn start(body: fn()) -> EspResult {
    EXIT.store(false, SeqCst);
    STOPPED.take(0);
    DEFERRED.lock().clear();
    {
        let mut state = STATE.lock();
        state.enabled = true;
        state.reset = None;
        state.posted = None;
        state.reattempts = 0;
        clear_link(&mut state);
    }
    // Priority and core as in ESP-IDF. The stack is larger than NimBLE's 4 KB:
    // Rust's log formatting needs more.
    let config = TaskConfig { name: c"nimble_host", stack: 6144, priority: 21, core: Some(0) };
    let mut task = HOST_TASK.lock();
    *task = Some(task::spawn(config, body)?);
    Ok(())
}
/// `nimble_port_stop`: ends the connection and the host task. After an error it
/// can be called again.
pub fn stop() -> Status {
    if HOST_TASK.lock().is_none() {
        return Err(EALREADY);
    }
    let (master, conn) = {
        let mut state = STATE.lock();
        state.enabled = false;
        (state.master, state.conn.as_ref().map(|c| (c.handle, c.terminating)))
    };
    match master {
        Master::Idle => {}
        Master::Discovering => drop(stop_discovery()),
        Master::Connecting { .. } => drop(command(op::LE_CREATE_CONN_CANCEL, &[])),
    }
    if let Some((handle, terminating)) = conn
        && (terminating || terminate_now(handle, REM_USER_CONN_TERM).is_ok())
    {
        for _ in 0..STOP_TIMEOUT_MS / 10 {
            if STATE.lock().conn.is_none() {
                break;
            }
            task::delay_ms(10);
        }
    }
    EXIT.store(true, SeqCst);
    PORT.wake();
    if !STOPPED.take(STOP_TIMEOUT_MS * 2) {
        return Err(ETIMEOUT);
    }
    *HOST_TASK.lock() = None;
    Ok(())
}
/// Runs `f` on the host task. One function can wait, a second call replaces it.
pub fn post(f: fn()) {
    STATE.lock().posted = Some(f);
    PORT.wake();
}
fn clear_link(state: &mut State) {
    state.master = Master::Idle;
    state.conn = None;
    state.procs.clear();
    state.tx.clear();
}
fn startup() -> Status {
    command(op::RESET, &[])?;
    // Disconnection, encryption, remote version, hardware error, LE meta.
    command(op::SET_EVENT_MASK, &0x2000_8000_0200_8890u64.to_le_bytes())?;
    // The first seven LE events, up to data length change.
    command(op::LE_SET_EVENT_MASK, &0x7fu64.to_le_bytes())?;
    let size = command(op::LE_READ_BUFFER_SIZE, &[])?;
    let addr = command(op::READ_BD_ADDR, &[])?;
    let mut state = STATE.lock();
    state.acl_len = (le16(&size, 0) as usize).clamp(27, 255);
    state.credits = size[2] as u16;
    state.has_public_addr = addr[..6] != [0; 6];
    Ok(())
}
/// The host task. Returns after [`stop`].
pub fn run() {
    let mut packet = Box::new([0; MAX_PACKET]);
    let mut synced = false;
    // `start` holds the lock until the handle of this task is known.
    drop(HOST_TASK.lock());
    while !EXIT.load(SeqCst) {
        let failure = STATE.lock().reset.take();
        if let Some(reason) = failure {
            if synced {
                reset(reason);
            }
            synced = false;
        }
        if !synced {
            if startup().is_err() {
                PORT.recv(&mut packet[..], SYNC_RETRY_MS);
                continue;
            }
            synced = true;
            if let Some(config) = CONFIG.get() {
                (config.sync)();
            }
        }
        let posted = STATE.lock().posted.take();
        if let Some(posted) = posted {
            posted();
        }
        let deferred = DEFERRED.lock().pop_front();
        if let Some(deferred) = deferred {
            handle_packet(&deferred);
            continue;
        }
        let wait = run_timers();
        let len = PORT.recv(&mut packet[..], wait);
        if len > 0 {
            handle_packet(&packet[..len]);
        }
    }
    STOPPED.give();
}
/// The controller failed: report everything as ended.
fn reset(reason: i32) {
    DEFERRED.lock().clear();
    let handle = STATE.lock().conn.as_ref().map(|c| c.handle);
    if let Some(handle) = handle {
        connection_broken(handle, reason);
    }
    let master = core::mem::replace(&mut STATE.lock().master, Master::Idle);
    match master {
        Master::Idle => {}
        Master::Discovering => gap_event(GapEvent::DiscComplete),
        Master::Connecting { .. } => gap_event(GapEvent::Connect { status: reason, conn: 0 }),
    }
    if let Some(config) = CONFIG.get() {
        (config.reset)(reason);
    }
}
/// Handles expired time limits. Returns the time until the next one.
fn run_timers() -> u32 {
    let now = now_ms();
    let mut state = STATE.lock();
    let mut next = i64::MAX;
    if let Master::Connecting { until: Some(until), cancelled } = state.master {
        if until > now {
            next = until;
        } else {
            state.master = Master::Connecting { until: None, cancelled };
            drop(state);
            // The controller answers with a connection event, which reports the
            // timeout.
            if command(op::LE_CREATE_CONN_CANCEL, &[]).is_err()
                && let Master::Connecting { until, .. } = &mut STATE.lock().master
            {
                *until = Some(now + CANCEL_RETRY_MS);
            }
            return 0;
        }
    }
    let handle = state.conn.as_ref().map(|c| c.handle);
    if let Some(until) = state.procs.front().and_then(|p| p.until) {
        if until > now {
            next = next.min(until);
        } else {
            let expired = state.procs.pop_front();
            drop(state);
            if let (Some(expired), Some(handle)) = (expired, handle) {
                fail(expired, handle, ETIMEOUT);
                let _ = terminate(handle, REM_USER_CONN_TERM);
            }
            return 0;
        }
    }
    if next == i64::MAX { FOREVER } else { (next - now) as u32 }
}

// GAP

/// `ble_hs_util_ensure_addr(0)` and `ble_hs_id_infer_auto(0)`: the type of our own
/// address.
pub fn own_addr_type() -> Status<u8> {
    if STATE.lock().has_public_addr { Ok(ADDR_PUBLIC) } else { Err(ENOADDR) }
}
/// Starts an active scan without a time limit. Each device is reported once per
/// kind of advertisement.
pub fn gap_disc(own_addr_type: u8) -> Status {
    {
        let state = STATE.lock();
        match state.master {
            Master::Connecting { .. } => return Err(EBUSY),
            Master::Discovering => return Err(EALREADY),
            Master::Idle if !state.enabled => return Err(EDISABLED),
            Master::Idle => {}
        }
    }
    // Active, 30 ms of every 30 ms (unit: 0.625 ms), no filter.
    command(op::LE_SET_SCAN_PARAMS, &[1, 0x30, 0, 0x30, 0, own_addr_type, 0])?;
    STATE.lock().master = Master::Discovering;
    command(op::LE_SET_SCAN_ENABLE, &[1, 1]).map(drop).inspect_err(|_| STATE.lock().master = Master::Idle)
}
fn stop_discovery() -> Status {
    command(op::LE_SET_SCAN_ENABLE, &[0, 0])?;
    STATE.lock().master = Master::Idle;
    Ok(())
}
/// `EALREADY` if no scan runs.
pub fn gap_disc_cancel() -> Status {
    let state = STATE.lock();
    if !state.enabled {
        return Err(EDISABLED);
    }
    if state.master != Master::Discovering {
        return Err(EALREADY);
    }
    drop(state);
    stop_discovery()
}
/// Starts to connect. `GapEvent::Connect` reports the result, `ETIMEOUT` after
/// `duration_ms`.
pub fn gap_connect(own_addr_type: u8, peer: &Addr, duration_ms: u32) -> Status {
    {
        let mut state = STATE.lock();
        match state.master {
            Master::Connecting { .. } => return Err(EALREADY),
            Master::Discovering => return Err(EBUSY),
            Master::Idle if !state.enabled => return Err(EDISABLED),
            Master::Idle => {}
        }
        if state.conn.is_some() {
            return Err(ENOMEM); // one connection only
        }
        if peer.kind > 3 {
            return Err(EINVAL);
        }
        state.target = (*peer, duration_ms as i64);
        state.master = Master::Connecting { cancelled: false, until: Some(now_ms() + duration_ms as i64) };
    }
    let mut params = [0; 25];
    params[..5].copy_from_slice(&[0x10, 0, 0x10, 0, 0]); // scan 10 ms of 10 ms, no filter list
    params[5] = peer.kind;
    params[6..12].copy_from_slice(&peer.val);
    params[12] = own_addr_type;
    // Interval 30 to 50 ms, latency 0, supervision timeout 2.56 s, no event length.
    for (at, value) in [(13, 24u16), (15, 40), (17, 0), (19, 0x100), (21, 0), (23, 0)] {
        params[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    if let Err(error) = command(op::LE_CREATE_CONN, &params) {
        STATE.lock().master = Master::Idle;
        return Err(error);
    }
    PORT.wake(); // the host task must know the time limit
    Ok(())
}
/// True while a connect call runs.
pub fn gap_conn_active() -> bool {
    matches!(STATE.lock().master, Master::Connecting { .. })
}
/// `GapEvent::Connect` with `EAPP` follows.
pub fn gap_conn_cancel() -> Status {
    let set = |value| {
        let mut state = STATE.lock();
        let Master::Connecting { cancelled, .. } = &mut state.master else { return Err(EALREADY) };
        *cancelled = value;
        Ok(())
    };
    set(true)?;
    command(op::LE_CREATE_CONN_CANCEL, &[]).map(drop).inspect_err(|_| {
        let _ = set(false);
    })
}
/// Closes the connection. `GapEvent::Disconnect` follows.
pub fn gap_terminate(conn: u16, reason: u8) -> Status {
    if !STATE.lock().enabled {
        return Err(EDISABLED);
    }
    terminate(conn, reason)
}
fn terminate(conn: u16, reason: u8) -> Status {
    if STATE.lock().conn(conn)?.terminating {
        return Err(EALREADY);
    }
    terminate_now(conn, reason)
}
fn terminate_now(conn: u16, reason: u8) -> Status {
    let handle = conn.to_le_bytes();
    command(op::DISCONNECT, &[handle[0], handle[1], reason])?;
    if let Ok(conn) = STATE.lock().conn(conn) {
        conn.terminating = true;
    }
    Ok(())
}
fn conn_update(opcode: u16, conn: u16, params: &UpdParams) -> Status {
    let mut data = [0; 14]; // the last four bytes: no event length
    let values = [conn, params.itvl_min, params.itvl_max, params.latency, params.supervision_timeout];
    for (to, value) in data.chunks_exact_mut(2).zip(values) {
        to.copy_from_slice(&value.to_le_bytes());
    }
    command(opcode, &data).map(drop)
}
/// `GapEvent::ConnUpdate` reports the result.
pub fn gap_update_params(conn: u16, params: &UpdParams) -> Status {
    {
        let mut state = STATE.lock();
        if !state.enabled {
            return Err(EDISABLED);
        }
        let conn = state.conn(conn)?;
        if conn.update_until.is_some_and(|until| until > now_ms()) {
            return Err(EALREADY);
        }
        conn.update_until = Some(now_ms() + UPDATE_TIMEOUT_MS);
    }
    conn_update(op::LE_CONN_UPDATE, conn, params).inspect_err(|_| {
        if let Ok(conn) = STATE.lock().conn(conn) {
            conn.update_until = None;
        }
    })
}
/// Asks the controller, so it can take a while. 127 if it does not know.
pub fn gap_conn_rssi(conn: u16) -> Status<i8> {
    command(op::READ_RSSI, &conn.to_le_bytes()).map(|data| data[2] as i8)
}
pub fn gap_conn_find(conn: u16) -> Status<ConnDesc> {
    STATE.lock().conn(conn).map(|c| c.desc)
}
/// 0 without this connection.
pub fn att_mtu(conn: u16) -> u16 {
    STATE.lock().conn(conn).map_or(0, |c| c.mtu)
}

// GATT client

fn add_proc(conn: u16, kind: Kind, arg: u32) -> Status {
    let mut state = STATE.lock();
    state.conn(conn)?;
    if state.procs.len() >= MAX_PROCS {
        return Err(ENOMEM);
    }
    state.procs.push_back(Proc { kind, arg, until: None });
    state.send_request();
    Ok(())
}
/// Finds the primary services with a 128-bit UUID (lowest byte first).
pub fn gattc_disc_svc_by_uuid(conn: u16, uuid: &[u8; 16], cb: SvcCb, arg: u32) -> Status {
    add_proc(conn, Kind::Svc { uuid: *uuid, prev: 0, cb }, arg)
}
pub fn gattc_disc_all_chrs(conn: u16, svc: &Svc, cb: ChrCb, arg: u32) -> Status {
    add_proc(conn, Kind::Chrs { prev: svc.start_handle.wrapping_sub(1), end: svc.end_handle, cb }, arg)
}
/// Write with a response.
pub fn gattc_write(conn: u16, attr: u16, data: &[u8], cb: WriteCb, arg: u32) -> Status {
    add_proc(conn, Kind::Write { attr, data: data.to_vec(), cb }, arg)
}
/// Never blocks. `ENOMEM` while too many writes wait for the radio.
pub fn gattc_write_no_rsp(conn: u16, attr: u16, data: &[u8]) -> Status {
    let mut state = STATE.lock();
    let room = state.conn(conn)?.mtu as usize - 3;
    if state.tx.iter().filter(|q| q.write).count() >= MAX_QUEUED_WRITES {
        return Err(ENOMEM);
    }
    let attr = attr.to_le_bytes();
    state.send_l2cap(CID_ATT, &[&[0x52, attr[0], attr[1]], &data[..data.len().min(room)]], true);
    Ok(())
}
/// Ends a procedure with an error.
fn fail(proc: Proc, conn: u16, error: i32) {
    match proc.kind {
        Kind::Svc { cb, .. } => cb(conn, Err(error), proc.arg),
        Kind::Chrs { cb, .. } => cb(conn, Err(error), proc.arg),
        Kind::Write { cb, .. } => cb(conn, Err(error), proc.arg),
    }
}

// Packets from the controller

fn handle_packet(packet: &[u8]) {
    if handle_reply(packet) {
        return;
    }
    match packet {
        [HCI_EVT, code, _, data @ ..] => handle_event(*code, data),
        [HCI_ACL, _, _, _, _, data @ ..] => handle_acl(le16(packet, 1), data),
        _ => {}
    }
}
fn handle_event(code: u8, data: &[u8]) {
    match (code, data) {
        (0x05, [0, _, _, reason, ..]) => disconnected(le16(data, 1), *reason),
        (0x0c, [status, ..]) if *status != CONN_ESTABLISHMENT => {
            // NimBLE reports a new link only now, after its first round trips.
            let handle = le16(data, 1);
            if STATE.lock().conn(handle).is_err() {
                return;
            }
            gap_event(GapEvent::Connect { status: 0, conn: handle });
            let handle = handle.to_le_bytes();
            // Ask for the longest packets: 251 bytes, 17040 us.
            let _ = command(op::LE_SET_DATA_LENGTH, &[handle[0], handle[1], 0xfb, 0, 0x90, 0x42]);
        }
        (0x10, _) => schedule_reset(ECONTROLLER),
        (0x13, [_, entries @ ..]) => {
            let mut state = STATE.lock();
            for entry in entries.chunks_exact(4) {
                if let Ok(conn) = state.conn(le16(entry, 0)) {
                    let count = le16(entry, 2).min(conn.outstanding);
                    conn.outstanding -= count;
                    state.credits += count;
                }
            }
            state.send_queued();
        }
        (0x3e, [subevent, data @ ..]) => handle_le_event(*subevent, data),
        _ => {}
    }
}
fn handle_le_event(subevent: u8, data: &[u8]) {
    match (subevent, data) {
        (0x01, data) if data.len() >= 18 => connected(data),
        (0x02, [count, reports @ ..]) => {
            let mut rest = reports;
            for _ in 0..*count {
                let [_, kind, a0, a1, a2, a3, a4, a5, len, data @ ..] = rest else { return };
                let Some((data, [rssi, next @ ..])) = data.split_at_checked(*len as usize) else { return };
                rest = next;
                // The scan may have ended in the meantime, also in a callback.
                if STATE.lock().master != Master::Discovering {
                    return;
                }
                let addr = Addr { kind: *kind, val: [*a0, *a1, *a2, *a3, *a4, *a5] };
                gap_event(GapEvent::Disc { addr, rssi: *rssi as i8, data });
            }
        }
        (0x03, [status, ..]) if data.len() >= 9 => {
            let handle = le16(data, 1);
            if let Ok(conn) = STATE.lock().conn(handle) {
                conn.update_until = None;
                if *status == 0 {
                    conn.desc.itvl = le16(data, 3);
                    conn.desc.latency = le16(data, 5);
                    conn.desc.supervision_timeout = le16(data, 7);
                }
            }
            let status = if *status == 0 { 0 } else { HCI_BASE + *status as i32 };
            gap_event(GapEvent::ConnUpdate { conn: handle, status });
        }
        (0x04, [status, ..]) if *status != CONN_ESTABLISHMENT => {
            let handle = le16(data, 1);
            if STATE.lock().conn(handle).is_ok() {
                let _ = command(op::READ_REMOTE_VERSION, &handle.to_le_bytes());
            }
        }
        // The peer asks for other connection parameters. Always accepted.
        (0x06, data) if data.len() >= 10 => {
            let params = UpdParams {
                itvl_min: le16(data, 2),
                itvl_max: le16(data, 4),
                latency: le16(data, 6),
                supervision_timeout: le16(data, 8),
            };
            let _ = conn_update(op::LE_CONN_PARAM_REPLY, le16(data, 0), &params);
        }
        _ => {}
    }
}
/// The end of a connect call.
fn connected(data: &[u8]) {
    let handle = le16(data, 1);
    let mut state = STATE.lock();
    let Master::Connecting { cancelled, .. } = state.master else { return };
    state.master = Master::Idle;
    if data[0] != 0 {
        drop(state);
        // 0x02 is the answer to our cancel command.
        let status = match (data[0], cancelled) {
            (0x02, true) => EAPP,
            (0x02, false) => ETIMEOUT,
            (code, _) => HCI_BASE + code as i32,
        };
        return gap_event(GapEvent::Connect { status, conn: CONN_HANDLE_NONE });
    }
    let mut val = [0; 6];
    val.copy_from_slice(&data[5..11]);
    state.conn = Some(Conn {
        handle,
        desc: ConnDesc {
            peer: Addr { kind: data[4], val },
            itvl: le16(data, 11),
            latency: le16(data, 13),
            supervision_timeout: le16(data, 15),
        },
        mtu: DEFAULT_MTU,
        outstanding: 0,
        terminating: false,
        update_until: None,
        rx: Vec::new(),
    });
    drop(state);
    let _ = command(op::LE_READ_REMOTE_FEATURES, &handle.to_le_bytes());
}
fn disconnected(handle: u16, reason: u8) {
    let mut state = STATE.lock();
    if state.conn(handle).is_err() {
        return;
    }
    if reason == CONN_ESTABLISHMENT && state.reattempts < MAX_REATTEMPTS {
        // The link never worked. Try again without telling the application.
        state.reattempts += 1;
        let (peer, duration_ms) = state.target;
        remove_connection(&mut state);
        drop(state);
        let _ = own_addr_type().and_then(|own| gap_connect(own, &peer, duration_ms as u32));
        return;
    }
    state.reattempts = 0;
    drop(state);
    connection_broken(handle, HCI_BASE + reason as i32);
}
fn remove_connection(state: &mut State) {
    // The controller dropped its packets with the connection.
    state.credits += state.conn.take().map_or(0, |c| c.outstanding);
    state.procs.clear();
    state.tx.clear();
}
fn connection_broken(handle: u16, reason: i32) {
    let updating = STATE.lock().conn(handle).is_ok_and(|c| c.update_until.take().is_some_and(|u| u > now_ms()));
    if updating {
        gap_event(GapEvent::ConnUpdate { conn: handle, status: reason });
    }
    let procs = core::mem::take(&mut STATE.lock().procs);
    for proc in procs {
        fail(proc, handle, ENOTCONN);
    }
    remove_connection(&mut STATE.lock());
    gap_event(GapEvent::Disconnect { conn: handle, reason });
}

/// Collects the parts of an L2CAP packet.
fn handle_acl(header: u16, data: &[u8]) {
    let handle = header & 0xfff;
    let packet = {
        let mut state = STATE.lock();
        let Ok(conn) = state.conn(handle) else { return };
        match header >> 12 & 3 {
            2 => conn.rx = data.to_vec(),
            1 if !conn.rx.is_empty() => conn.rx.extend_from_slice(data),
            _ => return conn.rx.clear(),
        }
        if conn.rx.len() < 4 {
            return;
        }
        let len = le16(&conn.rx, 0) as usize + 4;
        // Longer than our MTU or than announced: not for us.
        if len > PREFERRED_MTU as usize + 4 || conn.rx.len() > len {
            return conn.rx.clear();
        }
        if conn.rx.len() < len {
            return;
        }
        core::mem::take(&mut conn.rx)
    };
    let payload = &packet[4..];
    match le16(&packet, 2) {
        CID_ATT => handle_att(handle, payload),
        CID_SIGNALING => handle_signaling(handle, payload),
        // Pairing is not supported.
        CID_SECURITY if matches!(payload, [0x01 | 0x0b, ..]) => {
            STATE.lock().send_l2cap(CID_SECURITY, &[&[0x05, 0x05]], false);
        }
        _ => {}
    }
}
fn handle_signaling(handle: u16, data: &[u8]) {
    let [code, id, _, _, body @ ..] = data else { return };
    let reply: &[u8] = match code {
        // Parameter update request.
        0x12 if body.len() == 8 && le16(data, 2) == 8 => {
            let params = UpdParams {
                itvl_min: le16(body, 0),
                itvl_max: le16(body, 2),
                latency: le16(body, 4),
                supervision_timeout: le16(body, 6),
            };
            let rejected = !valid(&params) || gap_update_params(handle, &params).is_err();
            &[0x13, *id, 2, 0, rejected as u8, 0]
        }
        // Replies and rejects.
        0x01 | 0x03 | 0x05 | 0x07 | 0x0b | 0x13 | 0x15 => return,
        // Not understood.
        _ => &[0x01, *id, 2, 0, 0, 0],
    };
    STATE.lock().send_l2cap(CID_SIGNALING, &[reply], false);
}
/// Limits from the Bluetooth specification.
fn valid(params: &UpdParams) -> bool {
    let UpdParams { itvl_min, itvl_max, latency, supervision_timeout: timeout } = *params;
    (6..=3200).contains(&itvl_min)
        && (itvl_min..=3200).contains(&itvl_max)
        && latency <= 499
        && (10..=3200).contains(&timeout)
        && timeout as u32 * 4 > (1 + latency as u32) * itvl_max as u32
}

fn handle_att(handle: u16, pdu: &[u8]) {
    let reply = |pdu: &[u8]| STATE.lock().send_l2cap(CID_ATT, &[pdu], false);
    match pdu {
        // Notification and indication.
        [code @ (0x1b | 0x1d), _, _, data @ ..] => {
            gap_event(GapEvent::NotifyRx { conn: handle, attr: le16(pdu, 1), data });
            if *code == 0x1d {
                reply(&[0x1e]);
            }
        }
        // MTU request.
        [0x02, _, _] => {
            let own = PREFERRED_MTU.to_le_bytes();
            reply(&[0x03, own[0], own[1]]);
            let value = le16(pdu, 1).clamp(DEFAULT_MTU, PREFERRED_MTU);
            if let Ok(conn) = STATE.lock().conn(handle) {
                conn.mtu = value;
            }
            gap_event(GapEvent::Mtu { conn: handle, value });
        }
        // We have no attributes: searches find nothing, other handles are invalid.
        [code @ (0x04 | 0x06 | 0x08 | 0x10), h0, h1, ..] => reply(&[0x01, *code, *h0, *h1, 0x0a]),
        [code @ (0x0a | 0x0c | 0x12 | 0x16), h0, h1, ..] => reply(&[0x01, *code, *h0, *h1, 0x01]),
        [0x01 | 0x07 | 0x09 | 0x13, ..] => handle_response(handle, pdu),
        // Unknown commands and responses need no answer, unknown requests do.
        [code, ..] if code & 0x40 == 0 && code & 1 == 0 && *code != 0x1e => reply(&[0x01, *code, 0, 0, 0x06]),
        _ => {}
    }
}
/// A response to the request of the first procedure.
fn handle_response(handle: u16, pdu: &[u8]) {
    let Some(mut proc) = ({
        let mut state = STATE.lock();
        let sent = state.procs.front().is_some_and(|p| p.until.is_some());
        if sent { state.procs.pop_front() } else { None }
    }) else {
        return;
    };
    let more = match (pdu, &mut proc.kind) {
        (&[0x01, .., code], _) => {
            // "Attribute not found" is the normal end of a search.
            let search = !matches!(proc.kind, Kind::Write { .. });
            let error = if code == 0x0a && search { EDONE } else { ATT_BASE + code as i32 };
            fail(proc, handle, error);
            return STATE.lock().send_request();
        }
        ([0x07, list @ ..], Kind::Svc { prev, cb, .. }) => found_services(handle, list, prev, *cb, proc.arg),
        ([0x09, size, list @ ..], Kind::Chrs { prev, end, cb }) => {
            found_chrs(handle, *size as usize, list, prev, *end, *cb, proc.arg)
        }
        ([0x13], Kind::Write { cb, .. }) => {
            cb(handle, Ok(()), proc.arg);
            false
        }
        _ => {
            // Not the response to this request. Keep waiting.
            return STATE.lock().procs.push_front(proc);
        }
    };
    let mut state = STATE.lock();
    if more && state.conn(handle).is_ok() {
        proc.until = None;
        state.procs.push_back(proc);
    }
    state.send_request();
}
/// Reports the services and returns true if the search must go on.
fn found_services(conn: u16, list: &[u8], prev: &mut u16, cb: SvcCb, arg: u32) -> bool {
    for entry in list.chunks(4) {
        let svc = Svc { start_handle: le16(entry, 0), end_handle: le16(entry, 2) };
        if entry.len() < 4 || svc.end_handle <= *prev {
            cb(conn, Err(EBADDATA), arg);
            return false;
        }
        *prev = svc.end_handle;
        cb(conn, Ok(svc), arg);
    }
    if *prev == 0xffff {
        cb(conn, Err(EDONE), arg);
        return false;
    }
    true
}
fn found_chrs(conn: u16, size: usize, list: &[u8], prev: &mut u16, end: u16, cb: ChrCb, arg: u32) -> bool {
    for entry in list.chunks(size.max(1)) {
        // Handle, properties, value handle, then a 16- or 128-bit UUID.
        let uuid128 = match entry.len() {
            7 => None,
            21 => entry[5..].try_into().ok(),
            _ => {
                cb(conn, Err(EBADDATA), arg);
                return false;
            }
        };
        let attr = le16(entry, 0);
        if entry.len() != size || attr <= *prev {
            cb(conn, Err(EBADDATA), arg);
            return false;
        }
        *prev = attr;
        cb(conn, Ok(Chr { val_handle: le16(entry, 3), uuid128 }), arg);
    }
    if *prev == end {
        cb(conn, Err(EDONE), arg);
        return false;
    }
    true
}
