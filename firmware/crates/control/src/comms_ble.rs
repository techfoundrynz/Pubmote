//! Bluetooth LE transport: VESC packets over the Nordic UART service of a VESC
//! Express or VESC.
//!
//! [`ble_task`] owns the `trouble-host` stack. It has an executor of its own just above `Control`, so a write
//! leaves at once. The functions of the driver run on any task and never wait: they change [`STATE`], wake the
//! task, and queue writes in [`TX`]. So a slow HCI command never delays the stick.
use crate::comms::{CommsDriver, CommsType, DiscoveryCb, RecvCb, SendCb, comms_write_headers};
use alloc::boxed::Box;
use bt_hci::{
    cmd::{
        controller_baseband::SetEventMask,
        le::{LeConnUpdate, LeCreateConnCancel, LeReadRemoteFeatures, LeSetDataLength, LeSetEventMask},
        link_control::ReadRemoteVersionInformation,
    },
    param::{BdAddr, Duration as HciDuration, EventMask, FilterDuplicates, LeAdvReportsIter, LeEventMask},
    uuid::appearance,
};
use core::{
    ffi::CStr,
    future::{pending, poll_fn},
    pin::pin,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    task::Poll,
};
use embassy_futures::{
    join::{join, join5},
    select::{Either, Either3, select, select3},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal};
use embassy_time::{Duration, Timer, with_timeout};
use pm_core::vesc_utils::{VescParse, vesc_parse_packet, vesc_wrap_packet};
use pm_hal::{
    EspErr, EspResult, Exec, Pool, ble, exec, heap, logd, loge, logi, logw, poll_time,
    sync::{Critical, Mutex},
    time::now_ms,
};
use pm_settings::types::Mac;
use trouble_host::{
    __export::embassy_sync::blocking_mutex::raw::NoopRawMutex, // it uses another version
    gap::GAP_SERVICE_ATTRIBUTE_COUNT,
    prelude::{
        AddrKind, Address, AttributeServer, AttributeTable, BleHostError, Central, CentralConfig, ConnectConfig,
        Connection, DefaultPacketPool, Error, EventHandler, ExternalController, GapConfig, GattClient, GattConnection,
        GattConnectionEvent, HostResources, RequestedConnParams, ScanConfig, Scanner, Uuid,
    },
};

const TAG: &CStr = c"PUBREMOTE-BLE-DRV";

const RECONNECT_FAST_DELAY_MS: i64 = 500; // first retry after a link drop
const RECONNECT_SLOW_DELAY_MS: i64 = 2000; // later retries
const RSSI_POLL_INTERVAL: Duration = Duration::from_millis(1000);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// For the last HCI commands of a shutdown.
const STOP_TIMEOUT: Duration = Duration::from_millis(1000);
const STREAM_BYTES: usize = 512;
/// Writes that wait for the controller. More fail at once, and the transmitter then pauses. So after a stall the
/// board gets only a few old stick positions.
const MAX_QUEUED_WRITES: usize = 6;
/// A framed packet.
const MAX_FRAME: usize = 128 + 6;

const ADDR_PUBLIC: u8 = 0;
const ADDR_RANDOM: u8 = 1;
/// "Connection failed to be established": the link never worked.
const CONN_ESTABLISHMENT: u8 = 0x3e;
/// Such a connection is tried again this often, without telling anybody.
const MAX_REATTEMPTS: u32 = 3;

/// Status codes in the log. They have the numbers of NimBLE (`BLE_HS_E*`), as in the logs of firmware up to 0.12.
mod code {
    pub const ENOMEM: i32 = 6;
    pub const ENOTCONN: i32 = 7;
    pub const EAPP: i32 = 9;
    pub const EBADDATA: i32 = 10;
    pub const ECONTROLLER: i32 = 12;
    pub const ETIMEOUT: i32 = 13;
    pub const EBUSY: i32 = 15;
    pub const EALREADY: i32 = 2;
    pub const ATT_BASE: i32 = 0x100;
    pub const HCI_BASE: i32 = 0x200;
}

/// A 128-bit UUID of the Nordic UART service, lowest byte first.
const fn nus_uuid(id: u8) -> [u8; 16] {
    [0x9e, 0xca, 0xdc, 0x24, 0x0e, 0xe5, 0xa9, 0xe0, 0x93, 0xf3, 0xa3, 0xb5, id, 0x00, 0x40, 0x6e]
}
const NUS_SVC_UUID: [u8; 16] = nus_uuid(1);
const NUS_TX_CHR_UUID: [u8; 16] = nus_uuid(2); // write
const NUS_RX_CHR_UUID: [u8; 16] = nus_uuid(3); // notify

static IS_INITIALIZED: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy)]
struct Callbacks {
    recv: Option<RecvCb>,
    send: Option<SendCb>,
    discovery: Option<DiscoveryCb>,
}
static CALLBACKS: Critical<Callbacks> = Critical::new(Callbacks { recv: None, send: None, discovery: None });

/// Kind (public or random) and address, lowest byte first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Addr {
    kind: u8,
    val: Mac,
}
#[derive(Clone, Copy)]
struct Link {
    handle: u16,
    peer: Addr,
    mtu: u16,
    /// Attributes, 0 until they are found. We write to `tx`, `rx` notifies us.
    tx: u16,
    rx: u16,
    /// In units of 1.25 ms and 10 ms.
    interval: u16,
    latency: u16,
    timeout: u16,
    /// The task must close it.
    closing: bool,
}
/// What the radio does besides the link: one thing at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gap {
    Idle,
    /// With a number, because a new scan must report known devices again.
    Scanning(u32),
    Connecting {
        peer: Addr,
        cancelled: bool,
    },
}
struct State {
    /// The controller answers.
    synced: bool,
    /// Changes with every connect, disconnect and shutdown, so that writes for an old
    /// link are recognized.
    generation: u32,
    target: Option<Addr>,
    gap: Gap,
    scans: u32,
    link: Option<Link>,
    /// A new link that is not reported yet, see [`first_round_trips`]. It already counts as one.
    unreported: bool,
    reconnect_at: Option<i64>,
    rssi: i8,
    /// Writes that left `TX` but did not reach the controller yet.
    writes_in_stack: usize,
    /// Matching devices of the scan, for their address type.
    scanned: heapless::Vec<Addr, 16>,
}
static STATE: Critical<State> = Critical::new(State {
    synced: false,
    generation: 1,
    target: None,
    gap: Gap::Idle,
    scans: 0,
    link: None,
    unreported: false,
    reconnect_at: None,
    rssi: -50,
    writes_in_stack: 0,
    scanned: heapless::Vec::new(),
});
/// `STATE` changed.
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// A part of a packet, as large as the MTU allows.
struct Write {
    generation: u32,
    len: u8,
    data: [u8; MAX_FRAME],
}
static TX: Channel<CriticalSectionRawMutex, Write, MAX_QUEUED_WRITES> = Channel::new();
/// Keeps the parts of a packet together. Only taken without waiting.
static TX_MUTEX: Mutex<()> = Mutex::new(());

/// Static, not on the heap: it holds locks that the driver uses as well, and atomics do
/// not work in PSRAM. `ble_task` keeps it locked while BLE is on.
static CONTROLLER: embassy_sync::mutex::Mutex<CriticalSectionRawMutex, Option<ble::Controller>> =
    embassy_sync::mutex::Mutex::new(None);
static EXECUTOR_STARTED: AtomicBool = AtomicBool::new(false);
static START: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static STOPPED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// HCI status of the last failed connect call, 0 for none.
static CONNECT_STATUS: Critical<u8> = Critical::new(0);
static STARTED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// HCI status of a finished first round trip.
static ROUND_TRIP: Signal<CriticalSectionRawMutex, u8> = Signal::new();

type Hci<'a> = ExternalController<&'a ble::Controller, 4>;
type Stack<'a> = trouble_host::Stack<'a, Hci<'a>, DefaultPacketPool>;
type Client<'a> = GattClient<'a, Hci<'a>, DefaultPacketPool, 4>;

// The sizes come from `[env]` in `.cargo/config.toml`.
const _: () = assert!(trouble_host::config::DEFAULT_PACKET_POOL_MTU == ble::ATT_MTU as usize + 4);

fn shutting_down() -> bool {
    SHUTTING_DOWN.load(SeqCst)
}
fn link() -> Option<Link> {
    STATE.with(|s| s.link)
}
fn has_target() -> bool {
    STATE.with(|s| s.target.is_some())
}
fn status_code<E>(error: &BleHostError<E>) -> i32 {
    match error {
        BleHostError::BleHost(Error::Att(att)) => code::ATT_BASE + att.to_u8() as i32,
        BleHostError::BleHost(Error::Hci(hci)) => code::HCI_BASE + hci.to_status().into_inner() as i32,
        BleHostError::BleHost(Error::Timeout) => code::ETIMEOUT,
        BleHostError::BleHost(Error::Disconnected | Error::NotFound) => code::ENOTCONN,
        BleHostError::BleHost(Error::OutOfMemory) => code::ENOMEM,
        BleHostError::BleHost(_) => code::EBADDATA,
        BleHostError::Controller(_) => code::ECONTROLLER,
    }
}

// ---- What the radio should do

fn schedule_reconnect(delay_ms: i64) {
    STATE.with(|s| {
        if !shutting_down() && s.target.is_some() {
            s.reconnect_at = Some(now_ms() + delay_ms);
        }
    });
    WAKE.signal(());
}
/// Starts to connect to the target.
fn connect_target() -> Result<(), i32> {
    STATE.with(|s| match (s.gap, s.target) {
        (Gap::Connecting { .. }, _) => Err(code::EALREADY),
        (Gap::Scanning(_), _) => Err(code::EBUSY),
        // Only one connection is possible.
        (Gap::Idle, _) if s.link.is_some() || s.unreported => Err(code::ENOMEM),
        (Gap::Idle, None) => Ok(()),
        (Gap::Idle, Some(peer)) => {
            s.gap = Gap::Connecting { peer, cancelled: false };
            Ok(())
        }
    })?;
    WAKE.signal(());
    Ok(())
}
fn reconnect_on_host() {
    let synced = STATE.with(|s| s.synced);
    if shutting_down() || !has_target() || link().is_some() || !IS_INITIALIZED.load(SeqCst) {
        return;
    }
    if !synced {
        // For example after a controller reset. ble_on_sync connects too, this is
        // only a safety net.
        return schedule_reconnect(RECONNECT_SLOW_DELAY_MS);
    }
    logi!(TAG, "Reconnection timer fired, retrying BLE connection...");
    if let Err(rc) = connect_target()
        && rc != code::EALREADY
    {
        // Busy, for example with a scan. Try again, never stall.
        loge!(TAG, "Reconnect connect call failed; rc={rc}");
        schedule_reconnect(RECONNECT_SLOW_DELAY_MS);
    }
}
fn start_scan() {
    if !IS_INITIALIZED.load(SeqCst) {
        return;
    }
    let started = STATE.with(|s| match s.gap {
        _ if !s.synced => None,
        Gap::Connecting { .. } => Some(false),
        Gap::Scanning(_) => Some(true),
        Gap::Idle => {
            s.scans = s.scans.wrapping_add(1);
            s.gap = Gap::Scanning(s.scans);
            Some(true)
        }
    });
    match started {
        None => {}
        Some(true) => logi!(TAG, "BLE discovery started successfully"),
        Some(false) => loge!(TAG, "Error initiating BLE discovery; rc={}", code::EBUSY),
    }
    WAKE.signal(());
}
fn stop_scan() {
    STATE.with(|s| {
        if matches!(s.gap, Gap::Scanning(_)) {
            s.gap = Gap::Idle;
        }
    });
    WAKE.signal(());
    logi!(TAG, "BLE discovery stopped");
}
/// Closes the link. The end of it is reported later.
fn terminate() {
    STATE.with(|s| {
        if let Some(link) = &mut s.link {
            link.closing = true;
        }
    });
    WAKE.signal(());
}

// ---- Events

/// Runs on the BLE task.
fn on_controller_event(event: ble::Event) {
    match event {
        ble::Event::Started => STARTED.signal(()),
        ble::Event::ConnectFailed(status) => CONNECT_STATUS.set(status),
        ble::Event::RemoteFeatures(status) | ble::Event::RemoteVersion(status) => ROUND_TRIP.signal(status),
        ble::Event::BadAnswer => {
            loge!(TAG, "Impossible handles in the discovery - dropping connection to retry");
            terminate();
        }
        ble::Event::WriteSent => STATE.with(|s| s.writes_in_stack = s.writes_in_stack.saturating_sub(1)),
        ble::Event::ConnUpdated { status, interval, latency, timeout } => {
            let link = STATE.with(|s| {
                let link = s.link.as_mut()?;
                if status == 0 {
                    (link.interval, link.latency, link.timeout) = (interval, latency, timeout);
                }
                Some(*link)
            });
            if let Some(link) = link
                && !shutting_down()
            {
                logi!(
                    TAG,
                    "Conn params updated: interval={:.2}ms latency={} timeout={}ms (status={})",
                    link.interval as f64 * 1.25,
                    link.latency,
                    link.timeout as u32 * 10,
                    if status == 0 { 0 } else { code::HCI_BASE + status as i32 }
                );
            }
        }
    }
}
/// Gets the devices of a scan.
struct ScanReports;
impl EventHandler for ScanReports {
    fn on_adv_reports(&self, reports: LeAdvReportsIter) {
        for report in reports.map_while(Result::ok) {
            if !shutting_down() && matches!(STATE.with(|s| s.gap), Gap::Scanning(_)) {
                let mut val = [0; 6];
                val.copy_from_slice(report.addr.raw());
                on_disc(&Addr { kind: report.addr_kind.as_raw(), val }, report.rssi, report.data);
            }
        }
    }
}

struct AdvFields<'a> {
    name: Option<&'a [u8]>,
    uuids128: &'a [u8],
}
/// Reads the fields of an advertising report. One bad field spoils the whole report. The errors are NimBLE's, see
/// [`code`].
fn parse_adv_fields(mut data: &[u8]) -> Result<AdvFields<'_>, i32> {
    const EMSGSIZE: i32 = 4;
    let mut fields = AdvFields { name: None, uuids128: &[] };
    while let [len, rest @ ..] = data {
        let len = *len as usize;
        if len == 0 {
            return Err(code::EBADDATA);
        }
        let Some((field, next)) = rest.split_at_checked(len) else { return Err(EMSGSIZE) };
        data = next;
        let (kind, value) = (field[0], &field[1..]);
        let valid = match kind {
            0x01 | 0x0a | 0x11 | 0x1c => value.len() == 1,
            0x02 | 0x03 | 0x14 => value.len() % 2 == 0,
            0x04 | 0x05 | 0x1f => value.len() % 4 == 0,
            0x06 | 0x07 | 0x15 => value.len() % 16 == 0,
            0x10 => value.len() == 16,
            0x12 => value.len() == 4,
            0x16 => value.len() >= 2,
            0x17 | 0x18 => value.len() % 6 == 0,
            0x19 | 0x1a => value.len() == 2,
            0x1b => value.len() == 7,
            0x20 => value.len() >= 4,
            0x21 => value.len() >= 16,
            _ => true,
        };
        if !valid {
            return Err(code::EBADDATA);
        }
        match kind {
            0x06 | 0x07 | 0x15 => fields.uuids128 = value,
            0x08 | 0x09 => fields.name = Some(value),
            _ => {}
        }
    }
    Ok(fields)
}

fn on_disc(addr: &Addr, rssi: i8, data: &[u8]) {
    let mut fields = parse_adv_fields(data);
    // 31 bytes at most, up to the first zero.
    let name = fields.as_ref().ok().and_then(|f| f.name).unwrap_or(&[]);
    let name = &name[..name.len().min(31)];
    let name = name.split(|b| *b == 0).next().unwrap_or(&[]);
    let text = alloc::string::String::from_utf8_lossy(name);
    let [a0, a1, a2, a3, a4, a5] = addr.val;
    logi!(
        TAG,
        "Scan event: MAC={a5:02X}:{a4:02X}:{a3:02X}:{a2:02X}:{a1:02X}:{a0:02X}, RSSI={rssi}, parse_rc={}, Name='{text}'",
        fields.as_mut().err().map_or(0, |e| *e)
    );
    let Ok(fields) = fields else { return };

    let mut matches = false;
    for uuid in fields.uuids128.chunks_exact(16) {
        let u = |i: usize| uuid[15 - i];
        logi!(
            TAG,
            "  Adv UUID128: {:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            u(0),
            u(1),
            u(2),
            u(3),
            u(4),
            u(5),
            u(6),
            u(7),
            u(8),
            u(9),
            u(10),
            u(11),
            u(12),
            u(13),
            u(14),
            u(15)
        );
        if *uuid == NUS_SVC_UUID {
            matches = true;
            break;
        }
    }
    matches |= ["VESC", "Express", "PubRemote"].iter().any(|known| text.contains(known));
    if !matches {
        return;
    }
    logi!(TAG, "  -> MATCHED!");
    STATE.with(|s| {
        if !s.scanned.iter().any(|d| d.val == addr.val) {
            let _ = s.scanned.push(*addr); // full: the type is then a guess
        }
    });
    if let Some(cb) = CALLBACKS.get().discovery {
        cb(&addr.val, if name.is_empty() { "VESC BLE" } else { &text }, rssi as i32);
    }
}

/// Collects the packets, which can arrive in several notifications.
struct RxStream {
    buf: [u8; STREAM_BYTES],
    len: usize,
    payload: [u8; STREAM_BYTES],
}
impl RxStream {
    const fn new() -> Self {
        RxStream { buf: [0; STREAM_BYTES], len: 0, payload: [0; STREAM_BYTES] }
    }
    fn on_notify(&mut self, attr: u16, data: &[u8]) {
        let (link, rssi, has_target) = STATE.with(|s| (s.link, s.rssi, s.target.is_some()));
        let Some(link) = link else { return };
        if !has_target || attr != link.rx || shutting_down() {
            return;
        }
        let RxStream { buf, len, payload } = self;
        if *len + data.len() > buf.len() {
            logw!(TAG, "RX stream buffer overflow, clearing buffer");
            *len = 0;
        }
        if let Some(free) = buf.get_mut(*len..*len + data.len()) {
            free.copy_from_slice(data);
            *len += data.len();
        }
        let mut parsed = 0;
        while parsed < *len {
            match vesc_parse_packet(&buf[parsed..*len], payload) {
                VescParse::Packet { payload_len, consumed } => {
                    if let Some(cb) = CALLBACKS.get().recv {
                        cb(&link.peer.val, &payload[..payload_len], link.peer.kind, rssi as i32);
                    }
                    parsed += consumed;
                }
                VescParse::Incomplete => break,
                // Skip the bad byte.
                VescParse::Invalid { consumed } | VescParse::TooSmall { consumed } => parsed += consumed,
            }
        }
        buf.copy_within(parsed..*len, 0);
        *len -= parsed;
    }
}

fn on_connect_failed(status: i32) {
    STATE.with(|s| s.gap = Gap::Idle);
    if !shutting_down() {
        loge!(TAG, "BLE Connection failed; status={status}");
        schedule_reconnect(RECONNECT_SLOW_DELAY_MS);
    }
}
fn on_disconnected(reason: i32) {
    STATE.with(|s| {
        s.generation = s.generation.wrapping_add(1);
        s.link = None;
        s.writes_in_stack = 0;
    });
    TX.clear();
    if !shutting_down() {
        logi!(TAG, "BLE Disconnected; reason={reason}");
        schedule_reconnect(RECONNECT_FAST_DELAY_MS);
    }
}
fn ble_on_sync() {
    if shutting_down() {
        return;
    }
    logi!(TAG, "BLE Host synced");
    STATE.with(|s| s.synced = true);
    // A scan or connection may have been requested before the host was ready.
    if CALLBACKS.get().discovery.is_some() {
        start_scan();
    }
    if has_target() && link().is_none() {
        logi!(TAG, "Synced: connecting to deferred target peer...");
        let _ = connect_target();
    }
}
/// The stack stopped by itself: report everything as ended.
fn ble_on_reset(reason: i32) {
    if link().is_some() {
        on_disconnected(reason);
    }
    if matches!(STATE.with(|s| s.gap), Gap::Connecting { .. }) {
        on_connect_failed(reason);
    }
    loge!(TAG, "BLE host reset; reason={reason}");
    STATE.with(|s| {
        s.synced = false;
        s.unreported = false;
        s.gap = Gap::Idle;
        s.generation = s.generation.wrapping_add(1);
    });
}

// ---- The task

/// The first start of BLE brings up the thread. It stays, but a remote that only uses
/// ESP-NOW keeps the memory of its stack. Fails without that memory.
fn start_executor() -> EspResult {
    if EXECUTOR_STARTED.swap(true, SeqCst) {
        return Ok(());
    }
    exec::start(Exec::Bluetooth, |spawner| pm_hal::check(spawner.spawn(poll_time::measured("ble_task", ble_task()))))
        .inspect_err(|_| EXECUTOR_STARTED.store(false, SeqCst))
}
/// What the first start of BLE needs for the thread, in one piece. 0 when it runs already.
pub(crate) fn missing_stack() -> usize {
    if EXECUTOR_STARTED.load(SeqCst) { 0 } else { Exec::Bluetooth.stack() as usize + 2048 }
}
/// Runs the stack from each start of BLE to its shutdown. Does nothing while BLE is off.
async fn ble_task() {
    loop {
        START.wait().await;
        let slot = CONTROLLER.lock().await;
        let Some(controller) = &*slot else { continue };
        logi!(TAG, "BLE Host Task Started");
        while !shutting_down() {
            // The stack needs memory only while BLE is on, so it lives on the heap. Only
            // this task touches it, and it has no atomics, so PSRAM is fine.
            let end = Box::pin(session(controller)).await;
            if let Err(reason) = end
                && !shutting_down()
            {
                ble_on_reset(reason);
                Timer::after_millis(100).await;
            }
        }
        STATE.with(|s| {
            s.link = None;
            s.unreported = false;
            s.gap = Gap::Idle;
            s.writes_in_stack = 0;
        });
        TX.clear();
        drop(slot);
        STOPPED.signal(());
    }
}
/// The stack, until the shutdown or an error of the controller.
async fn session(controller: &ble::Controller) -> Result<(), i32> {
    let mut resources: HostResources<DefaultPacketPool, 1, 1> = HostResources::new();
    let stack: Stack = trouble_host::new(ExternalController::new(controller), &mut resources).build();
    STARTED.reset();
    let (mut receiver, mut control, mut sender) = stack.runner().split();
    // Before the start, these two would poll without a pause.
    let after_start = async {
        STARTED.wait().await;
        select(sender.run(), run_host(&stack)).await
    };
    let stack_end = match select3(receiver.run_with_handler(&ScanReports), control.run(), after_start).await {
        Either3::First(end) | Either3::Second(end) | Either3::Third(Either::First(end)) => end,
        Either3::Third(Either::Second(())) => return Ok(()),
    };
    Err(stack_end.map_or_else(|error| status_code(&error), |()| code::ECONTROLLER))
}
async fn run_host(stack: &Stack<'_>) {
    // `trouble-host` leaves out the ends of the first round trips on a new link. The
    // first command waits until the stack has set up the controller.
    let events = EventMask::new()
        .enable_le_meta(true)
        .enable_hardware_error(true)
        .enable_disconnection_complete(true)
        .enable_encryption_change_v1(true)
        .enable_encryption_key_refresh_complete(true)
        .enable_read_remote_version_information_complete(true);
    let _ = stack.command(SetEventMask::new(events)).await;
    let le_events = LeEventMask::new()
        .enable_le_conn_complete(true)
        .enable_le_adv_report(true)
        .enable_le_conn_update_complete(true)
        .enable_le_read_remote_features_page_0_complete(true)
        .enable_le_remote_conn_parameter_request(true)
        .enable_le_data_length_change(true);
    let _ = stack.command(LeSetEventMask::new(le_events)).await;
    ble_on_sync();

    let mut central = stack.central();
    while !shutting_down() {
        match STATE.with(|s| s.gap) {
            Gap::Idle => changed().await,
            Gap::Scanning(number) => scan(&mut central, number).await,
            Gap::Connecting { peer, .. } => connect(stack, &mut central, peer).await,
        }
    }
}
/// Waits until `STATE` changed. Also runs the reconnect timer.
async fn changed() {
    let Some(at) = STATE.with(|s| s.reconnect_at) else { return WAKE.wait().await };
    let left = (at - now_ms()).max(0) as u64;
    if let Either::Second(()) = select(WAKE.wait(), Timer::after_millis(left)).await {
        STATE.with(|s| s.reconnect_at = None);
        reconnect_on_host();
    }
}

async fn scan(central: &mut Central<'_, Hci<'_>, DefaultPacketPool>, number: u32) {
    // Active, because the names are in the scan responses. The controller reports each
    // device once.
    let config = ScanConfig {
        active: true,
        interval: Duration::from_millis(30),
        window: Duration::from_millis(30),
        filter_duplicates: FilterDuplicates::Enabled,
        ..Default::default()
    };
    let wanted = || !shutting_down() && STATE.with(|s| s.gap) == Gap::Scanning(number);
    match Scanner::new(central).scan(&config).await {
        Ok(session) => {
            while wanted() {
                changed().await;
            }
            let _ = with_timeout(STOP_TIMEOUT, session.stop()).await;
        }
        Err(error) => {
            loge!(TAG, "Error initiating BLE discovery; rc={}", status_code(&error));
            STATE.with(|s| s.gap = Gap::Idle);
        }
    }
}

/// Connects to `peer` and serves the link until it ends.
async fn connect<'a, 'b>(stack: &'a Stack<'b>, central: &mut Central<'a, Hci<'b>, DefaultPacketPool>, peer: Addr) {
    for attempt in 0.. {
        let connection = match create_connection(stack, central, peer).await {
            Ok(connection) => connection,
            Err(status) => return on_connect_failed(status),
        };
        STATE.with(|s| (s.gap, s.unreported) = (Gap::Idle, true));
        let reason = serve(stack, connection).await;
        if link().is_some() {
            return on_disconnected(code::HCI_BASE + reason as i32);
        }
        // The link was never reported, and nobody hears of its end. Try again only if the link never worked.
        let again = reason == CONN_ESTABLISHMENT && attempt < MAX_REATTEMPTS && !shutting_down();
        let again = STATE.with(|s| {
            s.unreported = false;
            let again = again && s.gap == Gap::Idle;
            if again {
                s.gap = Gap::Connecting { peer, cancelled: false };
            }
            again
        });
        if !again {
            return;
        }
    }
}
async fn create_connection<'a, 'b>(
    stack: &'a Stack<'b>,
    central: &mut Central<'a, Hci<'b>, DefaultPacketPool>,
    peer: Addr,
) -> Result<Connection<'a, DefaultPacketPool>, i32> {
    // `on_connected` asks for a shorter interval later.
    let config = ConnectConfig {
        scan_config: ScanConfig {
            filter_accept_list: &[Address::new(AddrKind::new(peer.kind), BdAddr::new(peer.val))],
            interval: Duration::from_millis(10),
            window: Duration::from_millis(10),
            ..Default::default()
        },
        connect_params: RequestedConnParams {
            min_connection_interval: Duration::from_millis(30),
            max_connection_interval: Duration::from_millis(50),
            max_latency: 0,
            supervision_timeout: Duration::from_millis(2560),
            min_event_length: Duration::from_ticks(0),
            max_event_length: Duration::from_ticks(0),
        },
    };
    let cancelled = async {
        while !shutting_down() && !matches!(STATE.with(|s| s.gap), Gap::Connecting { cancelled: true, .. }) {
            changed().await;
        }
    };
    CONNECT_STATUS.set(0);
    let mut attempt = pin!(central.connect(&config));
    let (result, own_end) = match select3(&mut attempt, Timer::after(CONNECT_TIMEOUT), cancelled).await {
        Either3::First(result) => (result, code::ETIMEOUT),
        ended => {
            // Do not just drop the attempt: if the link comes up at this moment, it
            // must be found and closed.
            let own_end = if matches!(ended, Either3::Second(())) { code::ETIMEOUT } else { code::EAPP };
            let _ = with_timeout(STOP_TIMEOUT, stack.command(LeCreateConnCancel::new())).await;
            (with_timeout(STOP_TIMEOUT, attempt).await.unwrap_or(Err(Error::Timeout.into())), own_end)
        }
    };
    result.map_err(|error| match (CONNECT_STATUS.get(), error) {
        // 0x02 is the answer to our cancel command.
        (0 | 0x02, BleHostError::BleHost(Error::Timeout)) => own_end,
        (0, error) => status_code(&error),
        (status, _) => code::HCI_BASE + status as i32,
    })
}

/// Everything on one link. Returns the HCI reason of its end.
async fn serve(stack: &Stack<'_>, connection: Connection<'_, DefaultPacketPool>) -> u8 {
    // A peer may read the name.
    let mut table: AttributeTable<NoopRawMutex, GAP_SERVICE_ATTRIBUTE_COUNT> = AttributeTable::new();
    let gap = GapConfig::Central(CentralConfig { name: "PubRemote Client", appearance: &appearance::UNKNOWN });
    let _ = gap.build(&mut table);
    let server = AttributeServer::<_, DefaultPacketPool, GAP_SERVICE_ATTRIBUTE_COUNT, 1>::new(table);
    let Ok(gatt) = connection.clone().with_attribute_server(&server) else { return CONN_ESTABLISHMENT };
    let work = async {
        first_round_trips(stack, &connection).await;
        if !shutting_down() && has_target() {
            on_connected(stack, &connection).await;
        } else {
            connection.disconnect();
        }
        pending::<()>().await
    };
    let closing = async {
        while !shutting_down() && !link().is_some_and(|l| l.closing) {
            changed().await;
        }
        connection.disconnect();
        if !shutting_down() {
            pending::<()>().await;
        }
        // Do not wait for ever: the controller is stopped next.
        Timer::after(STOP_TIMEOUT).await;
    };
    match select3(link_end(stack, &gatt), closing, work).await {
        Either3::First(reason) => reason,
        _ => 0x16, // closed by us
    }
}
/// Answers the peer. Returns the reason when the link ended.
async fn link_end(stack: &Stack<'_>, gatt: &GattConnection<'_, '_, DefaultPacketPool>) -> u8 {
    loop {
        match gatt.next().await {
            GattConnectionEvent::Disconnected { reason } => return reason.into_inner(),
            // Always accepted.
            GattConnectionEvent::RequestConnectionParams(request) => {
                let _ = request.accept(None, stack).await;
            }
            GattConnectionEvent::Gatt { event } => {
                if let Ok(reply) = event.accept() {
                    reply.send().await;
                }
            }
            _ => {}
        }
    }
}
/// A new link is reported only after these two questions to the peer. A link that never worked ends before.
async fn first_round_trips(stack: &Stack<'_>, connection: &Connection<'_, DefaultPacketPool>) {
    let handle = connection.handle();
    ROUND_TRIP.reset();
    if stack.async_command(LeReadRemoteFeatures::new(handle)).await.is_ok() {
        wait_round_trip().await;
    }
    if stack.async_command(ReadRemoteVersionInformation::new(handle)).await.is_ok() {
        wait_round_trip().await;
    }
}
async fn wait_round_trip() {
    if ROUND_TRIP.wait().await == CONN_ESTABLISHMENT {
        pending::<()>().await; // the end of the link follows
    }
}

/// Reports the new link, sets it up and serves it until it ends.
async fn on_connected(stack: &Stack<'_>, connection: &Connection<'_, DefaultPacketPool>) {
    let handle = connection.handle();
    let params = connection.params();
    let address = connection.peer_address();
    let mut peer = Addr { kind: address.kind.as_raw(), val: [0; 6] };
    peer.val.copy_from_slice(address.addr.raw());
    TX.clear();
    STATE.with(|s| {
        s.generation = s.generation.wrapping_add(1);
        s.unreported = false;
        s.writes_in_stack = 0;
        s.link = Some(Link {
            handle: handle.raw(),
            peer,
            mtu: connection.att_mtu(),
            tx: 0,
            rx: 0,
            interval: (params.conn_interval.as_micros() / 1250) as u16,
            latency: params.peripheral_latency,
            timeout: (params.supervision_timeout.as_millis() / 10) as u16,
            closing: false,
        });
    });
    logi!(TAG, "BLE Connected successfully! handle={}", handle.raw());
    // A slow interval cannot carry the control input: writes would fail and the input
    // would arrive late. 15 to 30 ms, 4 s supervision timeout.
    let update = LeConnUpdate::new(
        handle,
        HciDuration::from_u16(12),
        HciDuration::from_u16(24),
        0,
        HciDuration::from_u16(400),
        HciDuration::from_u16(0),
        HciDuration::from_u16(0),
    );
    if let Err(error) = stack.async_command(update).await {
        logw!(TAG, "Conn param update request failed; rc={}", status_code(&error));
    }
    // The longest packets: 251 bytes, 17040 us.
    let _ = stack.command(LeSetDataLength::new(handle, 251, 17040)).await;
    logi!(TAG, "Starting service discovery...");
    let client: Client = match GattClient::new(stack, connection).await {
        Ok(client) => client,
        Err(_) => return,
    };
    let Ok(mut notifications) = client.listen_all() else { return connection.disconnect() };
    let receive = async {
        let mut stream = Box::new(RxStream::new());
        loop {
            let packet = notifications.next().await;
            stream.on_notify(packet.handle(), packet.as_ref());
        }
    };
    let setup = async {
        if setup(&client).await.is_err() {
            // This link can never carry data. The reconnect logic starts again.
            connection.disconnect();
        }
    };
    let _ = join5(
        client.task(),
        receive,
        setup,
        transmit(&client),
        join(poll_rssi(stack, connection), watch_mtu(connection)),
    )
    .await;
}

/// Finds the Nordic UART service and switches its notifications on.
async fn setup(client: &Client<'_>) -> Result<(), ()> {
    let failed = |what: &str, rc: i32| {
        loge!(TAG, "{what} failed; status={rc} - dropping connection to retry");
    };
    let uuid = |bytes| Uuid::new_long(bytes);
    let services = client
        .services_by_uuid(&uuid(NUS_SVC_UUID))
        .await
        .map_err(|error| failed("Service discovery", status_code(&error)))?;
    if services.is_empty() {
        loge!(TAG, "NUS service not found - dropping connection to retry");
        return Err(());
    }
    for service in &services {
        let range = service.handle_range();
        logi!(TAG, "Discovered NUS Service: start_handle={}, end_handle={}", range.start(), range.end());
        let found = client
            .characteristics::<16>(service)
            .await
            .map_err(|error| failed("Characteristic discovery", status_code(&error)))?;
        for characteristic in &found {
            let handle = characteristic.handle;
            if characteristic.uuid == uuid(NUS_TX_CHR_UUID) {
                set_link(|l| l.tx = handle);
                logi!(TAG, "Discovered NUS TX (Write) Characteristic: handle={handle}");
            } else if characteristic.uuid == uuid(NUS_RX_CHR_UUID) {
                set_link(|l| l.rx = handle);
                logi!(TAG, "Discovered NUS RX (Notify) Characteristic: handle={handle}");
                logi!(TAG, "Subscribing to notifications on handle {handle}");
            }
        }
        logi!(TAG, "Characteristic discovery complete");
    }
    let rx = link().map_or(0, |l| l.rx);
    if rx == 0 {
        loge!(TAG, "NUS characteristics not found - dropping connection to retry");
        return Err(());
    }
    // The configuration descriptor (CCCD) follows the value.
    client
        .write_handle(rx.wrapping_add(1), &1u16.to_le_bytes())
        .await
        .map_err(|error| failed("CCCD write", status_code(&error)))?;
    logi!(TAG, "Successfully subscribed to notifications");
    send_connection_init_dummy();
    Ok(())
}
fn set_link(change: impl FnOnce(&mut Link)) {
    STATE.with(|s| s.link.as_mut().map(change));
}
/// Stock VESC Express firmware learns the connection only from the first write, so
/// send a packet that it ignores (10 is REM_PAIR_INIT).
fn send_connection_init_dummy() {
    if !ble_is_connected() {
        // The link stays: it can still carry telemetry.
        return logw!(TAG, "Cannot send dummy packet: nus_tx_handle is still 0");
    }
    logi!(TAG, "Sending connection-init dummy packet to VESC Express...");
    let target = STATE.with(|s| s.target.map_or([0; 6], |t| t.val));
    let _ = ble_driver_send(&target, &[10, 0, 0, 0, 0]);
}
/// Passes the queued writes on.
async fn transmit(client: &Client<'_>) {
    loop {
        let write = TX.receive().await;
        let attr = STATE.with(|s| {
            let link = s.link.filter(|l| l.tx != 0 && s.generation == write.generation)?;
            s.writes_in_stack += 1;
            Some(link.tx)
        });
        let Some(attr) = attr else { continue };
        let data = &write.data[..write.len as usize];
        if let Err(error) = client.write_handle_without_response(attr, data).await {
            STATE.with(|s| s.writes_in_stack = s.writes_in_stack.saturating_sub(1));
            logw!(TAG, "ble_gattc_write_no_rsp_flat chunk failed; rc={}", status_code(&error));
        }
    }
}
/// The answer can take hundreds of milliseconds under load. Nothing waits for it.
async fn poll_rssi(stack: &Stack<'_>, connection: &Connection<'_, DefaultPacketPool>) {
    loop {
        // The controller answers +127 when it has no fresh value. Keep the old one then,
        // a real RSSI is always negative.
        if let Ok(rssi) = connection.rssi(stack).await
            && rssi < 0
        {
            STATE.with(|s| s.rssi = rssi);
        }
        Timer::after(RSSI_POLL_INTERVAL).await;
    }
}
/// The peer can ask for a larger MTU at any time. Looks at it whenever this task runs.
async fn watch_mtu(connection: &Connection<'_, DefaultPacketPool>) {
    poll_fn(|_| {
        let mtu = connection.att_mtu();
        let changed = STATE.with(|s| s.link.as_mut().is_some_and(|l| core::mem::replace(&mut l.mtu, mtu) != mtu));
        if changed {
            logi!(TAG, "MTU size updated to {mtu}; conn_handle={}", connection.handle().raw());
        }
        Poll::Pending
    })
    .await
}

// ---- Start and stop

pub(super) async fn ble_driver_init() -> EspResult {
    if IS_INITIALIZED.load(SeqCst) {
        return if shutting_down() { Err(EspErr::INVALID_STATE) } else { Ok(()) };
    }
    // Let the memory of the Wi-Fi tasks be freed.
    Timer::after_millis(200).await;
    logi!(TAG, "Initializing BLE driver...");
    logi!(
        TAG,
        "Free heap: {} bytes (Internal DRAM: {} bytes, Max Block: {} bytes)",
        heap::free_size(Pool::Default),
        heap::free_size(Pool::Internal),
        heap::largest_block(Pool::Internal)
    );
    STATE.with(|s| {
        s.synced = false;
        s.target = None;
        s.gap = Gap::Idle;
        s.link = None;
        s.unreported = false;
        s.reconnect_at = None;
        s.rssi = -50;
        s.scanned.clear();
    });
    let open = || {
        exec::on_worker(|| {
            start_executor()?;
            let mut slot = CONTROLLER.try_lock().map_err(|_| EspErr::INVALID_STATE)?;
            *slot = Some(ble::open(on_controller_event)?);
            Ok::<_, EspErr>(())
        })
    };
    let mut result = open().await;
    // The controller needs large blocks of internal memory. Right after a Wi-Fi deinit
    // they may not be free yet, so a first failure can pass.
    for attempt in 1..=3 {
        let Err(error) = &result else { break };
        logw!(
            TAG,
            "nimble_port_init failed (rc={}); retrying after cleanup delay ({attempt}/3). Internal: {}, Max Block: {}",
            error.0,
            heap::free_size(Pool::Internal),
            heap::largest_block(Pool::Internal)
        );
        Timer::after_millis(400).await;
        result = open().await;
    }
    result.map_err(|error| {
        loge!(
            TAG,
            "Failed to initialize nimble port; rc={}. Free heap: {} (Internal: {}, Max Block: {})",
            error.0,
            heap::free_size(Pool::Default),
            heap::free_size(Pool::Internal),
            heap::largest_block(Pool::Internal)
        );
        EspErr::FAIL
    })?;
    SHUTTING_DOWN.store(false, SeqCst);
    IS_INITIALIZED.store(true, SeqCst);
    STOPPED.reset();
    WAKE.reset();
    START.signal(());
    Ok(())
}

/// After an error the driver stays initialized and refuses to work. Call it again to
/// continue the shutdown.
pub(super) async fn ble_driver_deinit() -> EspResult {
    if !IS_INITIALIZED.load(SeqCst) {
        return Ok(());
    }
    logi!(TAG, "Deinitializing BLE driver...");
    SHUTTING_DOWN.store(true, SeqCst);
    let connecting = STATE.with(|s| {
        s.generation = s.generation.wrapping_add(1);
        s.target = None;
        s.reconnect_at = None;
        matches!(s.gap, Gap::Connecting { .. })
    });
    if connecting {
        logi!(TAG, "Canceling active connection attempt during deinit");
    }
    WAKE.signal(());
    // The task closes the link, the connect call and the scan, each with a time limit.
    if with_timeout(STOP_TIMEOUT * 5, STOPPED.wait()).await.is_err() {
        loge!(TAG, "nimble_port_stop failed: {}; refusing WiFi handoff", code::ETIMEOUT);
        return Err(EspErr::FAIL);
    }
    exec::on_worker(|| CONTROLLER.try_lock().map(|mut slot| drop(slot.take())).unwrap_or(())).await;
    STATE.with(|s| s.synced = false);
    IS_INITIALIZED.store(false, SeqCst);
    Ok(())
}

// ---- Functions of the driver

/// Queues one write without response. Fails at once if too many wait.
fn queue_write(generation: u32, part: &[u8]) -> Result<(), i32> {
    let mut write = Write { generation, len: part.len() as u8, data: [0; MAX_FRAME] };
    write.data[..part.len()].copy_from_slice(part);
    if TX.len() + STATE.with(|s| s.writes_in_stack) >= MAX_QUEUED_WRITES {
        return Err(code::ENOMEM);
    }
    TX.try_send(write).map_err(|_| code::ENOMEM)
}
/// Frames the payload and writes it in parts of the MTU.
fn ble_send_locked(data: &[u8]) -> EspResult {
    let (generation, link) = STATE.with(|s| (s.generation, s.link));
    let (handle, attr, mtu) = link.map_or((0xffff, 0, 0), |l| (l.handle, l.tx, l.mtu));
    if attr == 0 {
        logd!(TAG, "ble_driver_send failed: ble_conn_handle={handle}, nus_tx_handle={attr}");
        return Err(EspErr::INVALID_STATE);
    }
    let mut wrapped = [0; 128];
    let wrapped_len = comms_write_headers(&mut wrapped, data, CommsType::Ble);
    if wrapped_len == 0 {
        return Err(EspErr::INVALID_SIZE);
    }
    let mut packet = [0; MAX_FRAME];
    let len = vesc_wrap_packet(&wrapped[..wrapped_len], &mut packet);
    if len == 0 {
        return Err(EspErr::FAIL);
    }
    let same_link = || !shutting_down() && generation == STATE.with(|s| s.generation);
    // An ATT write has a header of 3 bytes.
    let max_payload = if mtu > 3 { mtu as usize - 3 } else { 20 };
    for part in packet[..len].chunks(max_payload) {
        if !same_link() {
            return Err(EspErr::INVALID_STATE);
        }
        if let Err(rc) = queue_write(generation, part) {
            logw!(TAG, "ble_gattc_write_no_rsp_flat chunk failed; rc={rc}");
            return Err(EspErr::FAIL);
        }
    }
    if same_link() { Ok(()) } else { Err(EspErr::INVALID_STATE) }
}
fn ble_driver_send(peer: &Mac, data: &[u8]) -> EspResult {
    let guard = if shutting_down() { None } else { TX_MUTEX.try_lock() };
    let result = if guard.is_none() || shutting_down() { Err(EspErr::INVALID_STATE) } else { ble_send_locked(data) };
    if let Some(cb) = CALLBACKS.get().send {
        cb(peer, result.is_ok());
    }
    result
}

fn ble_driver_connect_peer(peer: &Mac, channel: u8) -> EspResult {
    if !IS_INITIALIZED.load(SeqCst) || shutting_down() {
        return Err(EspErr::INVALID_STATE);
    }
    let [a0, a1, a2, a3, a4, a5] = *peer;
    logi!(TAG, "BLE connecting to peer: {a0:02X}:{a1:02X}:{a2:02X}:{a3:02X}:{a4:02X}:{a5:02X}");
    stop_scan();

    let (link, synced) = STATE.with(|s| {
        // The address type is known from the scan or saved as the channel.
        let scanned = s.scanned.iter().find(|d| d.val == *peer).map(|device| device.kind);
        let kind = scanned.unwrap_or(match channel & 0x7f {
            saved @ 0..=1 => saved,
            _ => ADDR_PUBLIC,
        });
        s.target = Some(Addr { kind, val: *peer });
        (s.link, s.synced)
    });
    if link.is_some_and(|l| l.peer.val == *peer) {
        if ble_is_connected() {
            logi!(TAG, "Already connected to peer");
        } else {
            // The setup failed earlier. The end of the link starts it again.
            logw!(TAG, "Connected to peer but NUS not ready - restarting link");
            terminate();
        }
        return Ok(());
    }
    if !synced {
        logi!(TAG, "BLE Host not synced yet, connection deferred");
        return Ok(());
    }
    match connect_target() {
        Ok(()) | Err(code::EALREADY) => Ok(()),
        Err(rc) => {
            loge!(TAG, "Failed to connect; rc={rc}");
            Err(EspErr::FAIL)
        }
    }
}
fn ble_driver_disconnect_peer() {
    logi!(TAG, "BLE disconnecting peer");
    terminate();
    let cancelled = STATE.with(|s| {
        s.target = None;
        s.generation = s.generation.wrapping_add(1);
        s.reconnect_at = None;
        let Gap::Connecting { cancelled, .. } = &mut s.gap else { return false };
        *cancelled = true;
        true
    });
    if cancelled {
        logi!(TAG, "Canceling active connection attempt");
    }
    WAKE.signal(());
}

pub struct BleDriver;
pub static BLE_DRIVER: BleDriver = BleDriver;

impl CommsDriver for BleDriver {
    fn is_initialized(&self) -> bool {
        IS_INITIALIZED.load(SeqCst)
    }
    fn register_recv_cb(&self, cb: Option<RecvCb>) -> EspResult {
        CALLBACKS.with(|c| c.recv = cb);
        Ok(())
    }
    fn register_send_cb(&self, cb: Option<SendCb>) -> EspResult {
        CALLBACKS.with(|c| c.send = cb);
        Ok(())
    }
    /// Also starts or stops the scan.
    fn register_discovery_cb(&self, cb: Option<DiscoveryCb>) -> EspResult {
        CALLBACKS.with(|c| c.discovery = cb);
        if cb.is_some() {
            start_scan();
        } else {
            stop_scan();
        }
        Ok(())
    }
    fn send(&self, peer: &Mac, data: &[u8]) -> EspResult {
        ble_driver_send(peer, data)
    }
    fn connect_peer(&self, peer: &Mac, channel: u8) -> EspResult {
        ble_driver_connect_peer(peer, channel)
    }
    fn disconnect_peer(&self, _peer: &Mac) -> EspResult {
        ble_driver_disconnect_peer();
        Ok(())
    }
    fn peer_exists(&self, peer: &Mac) -> bool {
        STATE.with(|s| s.target.is_some_and(|t| t.val == *peer))
    }
    /// The address type, with bit 7 set.
    fn get_peer_channel(&self, peer: &Mac) -> u8 {
        STATE.with(|s| s.target).filter(|t| t.val == *peer).map_or(ADDR_RANDOM, |t| t.kind) | 0x80
    }
    fn set_channel(&self, _channel: u8) -> EspResult {
        Ok(())
    }
}

pub fn ble_is_connected() -> bool {
    link().is_some_and(|l| l.tx != 0)
}

/// For tests: forgets everything. The tasks of the test must be gone.
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub fn reset() {
    IS_INITIALIZED.store(false, SeqCst);
    SHUTTING_DOWN.store(true, SeqCst);
    CALLBACKS.set(Callbacks { recv: None, send: None, discovery: None });
    STATE.with(|s| {
        (s.synced, s.generation, s.target, s.gap) = (false, 1, None, Gap::Idle);
        (s.link, s.unreported, s.reconnect_at, s.rssi, s.writes_in_stack) = (None, false, None, -50, 0);
        s.scanned.clear();
    });
    EXECUTOR_STARTED.store(false, SeqCst);
    WAKE.reset();
    START.reset();
    STOPPED.reset();
    if let Ok(mut slot) = CONTROLLER.try_lock() {
        *slot = None;
    }
    STARTED.reset();
    ROUND_TRIP.reset();
    TX.clear();
}
