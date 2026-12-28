//! Bluetooth LE transport: VESC packets over the Nordic UART service of a VESC
//! Express or VESC.
use super::{
    comms::{CommsDriver, CommsType, DiscoveryCb, RecvCb, SendCb, comms_write_headers},
    settings_types::Mac,
    vesc_utils::{VescParse, vesc_parse_packet, vesc_wrap_packet},
};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI8, AtomicU16, AtomicU32, Ordering::SeqCst},
};
use pm_hal::{
    EspErr, EspResult, Pool,
    ble::{self, Addr, CONN_HANDLE_NONE, Chr, GapEvent, Status, Svc, UpdParams, err},
    heap, logd, loge, logi, logw,
    sync::{Critical, Mutex},
    task::{self, PsramStack, TaskConfig},
    timer::Timer,
};

const TAG: &CStr = c"PUBREMOTE-BLE-DRV";

const RECONNECT_FAST_DELAY_US: u64 = 500_000; // first retry after a link drop
const RECONNECT_SLOW_DELAY_US: u64 = 2_000_000; // later retries
const RSSI_POLL_INTERVAL_MS: u32 = 1000;
const CONNECT_TIMEOUT_MS: u32 = 30_000;
const STREAM_BYTES: usize = 512;

/// A 128-bit UUID of the Nordic UART service, lowest byte first.
const fn nus_uuid(id: u8) -> [u8; 16] {
    [0x9e, 0xca, 0xdc, 0x24, 0x0e, 0xe5, 0xa9, 0xe0, 0x93, 0xf3, 0xa3, 0xb5, id, 0x00, 0x40, 0x6e]
}
const NUS_SVC_UUID: [u8; 16] = nus_uuid(1);
const NUS_TX_CHR_UUID: [u8; 16] = nus_uuid(2); // write
const NUS_RX_CHR_UUID: [u8; 16] = nus_uuid(3); // notify

static IS_INITIALIZED: AtomicBool = AtomicBool::new(false);
static IS_SYNCED: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(true);
/// Changes with every connect, disconnect and shutdown, so that late callbacks
/// and writes of an old link are recognized.
static SESSION_GENERATION: AtomicU32 = AtomicU32::new(1);
static TX_MUTEX: Mutex<()> = Mutex::new(());
static HOST_QUEUE_MUTEX: Mutex<()> = Mutex::new(());
static HOST_STOPPED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Callbacks {
    recv: Option<RecvCb>,
    send: Option<SendCb>,
    discovery: Option<DiscoveryCb>,
}
static CALLBACKS: Critical<Callbacks> = Critical::new(Callbacks { recv: None, send: None, discovery: None });

static CONN_HANDLE: AtomicU16 = AtomicU16::new(CONN_HANDLE_NONE);
static NUS_TX_HANDLE: AtomicU16 = AtomicU16::new(0); // we write to it
static NUS_RX_HANDLE: AtomicU16 = AtomicU16::new(0); // it notifies us
static CCCD_SUBSCRIBED: AtomicBool = AtomicBool::new(false);
static DISCOVERY_COMPLETE: AtomicBool = AtomicBool::new(false);
static NUS_SVC_FOUND: AtomicBool = AtomicBool::new(false);

static TARGET_PEER: Critical<Addr> = Critical::new(Addr { kind: ble::ADDR_RANDOM, val: [0; 6] });
static HAS_TARGET_PEER: AtomicBool = AtomicBool::new(false);
static RECONNECT_TIMER: Mutex<Option<Timer>> = Mutex::new(None);

static CACHED_RSSI: AtomicI8 = AtomicI8::new(-50);
static RSSI_POLL_RUNNING: AtomicBool = AtomicBool::new(false);
/// The task may wait for an HCI command, so it must end by itself.
static RSSI_POLL_SHOULD_EXIT: AtomicBool = AtomicBool::new(false);
static RSSI_POLL_STACK: PsramStack = PsramStack::new();

struct ScanCache {
    devices: [Addr; 16],
    count: usize,
}
/// Matching devices of the scan, for their address type.
static SCAN_CACHE: Critical<ScanCache> =
    Critical::new(ScanCache { devices: [Addr { kind: 0, val: [0; 6] }; 16], count: 0 });

/// Collects the packets, which can arrive in several notifications.
struct RxStream {
    buf: [u8; STREAM_BYTES],
    len: usize,
    payload: [u8; STREAM_BYTES],
}
static RX_STREAM: Mutex<RxStream> = Mutex::new(RxStream { buf: [0; STREAM_BYTES], len: 0, payload: [0; STREAM_BYTES] });

fn shutting_down() -> bool {
    SHUTTING_DOWN.load(SeqCst)
}
fn connected() -> bool {
    CONN_HANDLE.load(SeqCst) != CONN_HANDLE_NONE
}
fn terminate(conn: u16) {
    let _ = ble::gap_terminate(conn, ble::REM_USER_CONN_TERM);
}
/// The status code of a call for the log.
fn code(status: Status) -> i32 {
    status.err().unwrap_or(0)
}

/// Asks for the RSSI on a task of its own. The answer can take hundreds of
/// milliseconds under load. In the sender that would stop the input packets, and
/// the board stops its telemetry after 1 s without them.
fn rssi_poll_task() {
    while !RSSI_POLL_SHOULD_EXIT.load(SeqCst) {
        let conn = CONN_HANDLE.load(SeqCst);
        if IS_SYNCED.load(SeqCst) && conn != CONN_HANDLE_NONE {
            // The controller answers +127 when it has no fresh value. Keep the old
            // one then, a real RSSI is always negative.
            if let Ok(rssi) = ble::gap_conn_rssi(conn)
                && rssi < 0
            {
                CACHED_RSSI.store(rssi, SeqCst);
            }
        }
        // Sleep in short steps, so that deinit does not wait for a full interval.
        for _ in 0..RSSI_POLL_INTERVAL_MS / 100 {
            if RSSI_POLL_SHOULD_EXIT.load(SeqCst) {
                break;
            }
            task::delay_ms(100);
        }
    }
    RSSI_POLL_RUNNING.store(false, SeqCst);
}

fn schedule_reconnect(delay_us: u64) {
    if shutting_down() || !HAS_TARGET_PEER.load(SeqCst) {
        return;
    }
    if let Some(timer) = &*RECONNECT_TIMER.lock() {
        // An armed timer cannot be started again.
        timer.stop();
        if let Err(error) = timer.start_once(delay_us) {
            loge!(TAG, "Failed to arm BLE reconnect timer: {error}");
        }
    }
}
fn stop_reconnect() {
    if let Some(timer) = &*RECONNECT_TIMER.lock() {
        timer.stop();
    }
}

fn current_session(conn: u16, generation: u32) -> bool {
    !shutting_down() && conn == CONN_HANDLE.load(SeqCst) && generation == SESSION_GENERATION.load(SeqCst)
}

fn subscribe_to_notifications(conn: u16, value_handle: u16) {
    logi!(TAG, "Subscribing to notifications on handle {value_handle}");
    // The configuration descriptor (CCCD) follows the value.
    let result = ble::gattc_write(
        conn,
        value_handle.wrapping_add(1),
        &1u16.to_le_bytes(),
        ble_on_write_cccd,
        SESSION_GENERATION.load(SeqCst),
    );
    if let Err(rc) = result {
        loge!(TAG, "Failed to write CCCD descriptor; rc={rc}");
    }
}

/// Stock VESC Express firmware learns the connection only from the first write, so
/// send a packet that it ignores (10 is REM_PAIR_INIT).
fn send_connection_init_dummy() {
    if NUS_TX_HANDLE.load(SeqCst) != 0 {
        logi!(TAG, "Sending connection-init dummy packet to VESC Express...");
        let _ = ble_driver_send(&TARGET_PEER.get().val, &[10, 0, 0, 0, 0]);
    } else {
        logw!(TAG, "Cannot send dummy packet: nus_tx_handle is still 0");
    }
}

// In these callbacks a link that can never carry data is dropped, so that the
// reconnect logic starts again.

fn ble_on_write_cccd(conn: u16, status: Status, generation: u32) {
    if !current_session(conn, generation) {
        return;
    }
    match status {
        Ok(()) => {
            logi!(TAG, "Successfully subscribed to notifications");
            CCCD_SUBSCRIBED.store(true, SeqCst);
            if DISCOVERY_COMPLETE.load(SeqCst) {
                send_connection_init_dummy();
            }
        }
        Err(status) => {
            loge!(TAG, "CCCD write failed; status={status} - dropping connection to retry");
            terminate(conn);
        }
    }
}
fn ble_on_disc_chrs(conn: u16, result: Status<Chr>, generation: u32) {
    if !current_session(conn, generation) {
        return;
    }
    match result {
        Ok(Chr { val_handle, uuid128: Some(NUS_TX_CHR_UUID) }) => {
            NUS_TX_HANDLE.store(val_handle, SeqCst);
            logi!(TAG, "Discovered NUS TX (Write) Characteristic: handle={val_handle}");
        }
        Ok(Chr { val_handle, uuid128: Some(NUS_RX_CHR_UUID) }) => {
            NUS_RX_HANDLE.store(val_handle, SeqCst);
            logi!(TAG, "Discovered NUS RX (Notify) Characteristic: handle={val_handle}");
            subscribe_to_notifications(conn, val_handle);
        }
        Ok(_) => {}
        Err(err::EDONE) => {
            logi!(TAG, "Characteristic discovery complete");
            DISCOVERY_COMPLETE.store(true, SeqCst);
            if CCCD_SUBSCRIBED.load(SeqCst) {
                send_connection_init_dummy();
            } else if NUS_RX_HANDLE.load(SeqCst) == 0 || NUS_TX_HANDLE.load(SeqCst) == 0 {
                loge!(TAG, "NUS characteristics not found - dropping connection to retry");
                terminate(conn);
            }
        }
        Err(status) => {
            loge!(TAG, "Characteristic discovery failed; status={status} - dropping connection to retry");
            terminate(conn);
        }
    }
}
fn ble_on_disc_svc(conn: u16, result: Status<Svc>, generation: u32) {
    if !current_session(conn, generation) {
        return;
    }
    match result {
        Ok(service) => {
            logi!(
                TAG,
                "Discovered NUS Service: start_handle={}, end_handle={}",
                service.start_handle,
                service.end_handle
            );
            NUS_SVC_FOUND.store(true, SeqCst);
            let _ = ble::gattc_disc_all_chrs(conn, &service, ble_on_disc_chrs, generation);
        }
        Err(err::EDONE) => {
            logd!(TAG, "Service discovery complete");
            if !NUS_SVC_FOUND.load(SeqCst) {
                loge!(TAG, "NUS service not found - dropping connection to retry");
                terminate(conn);
            }
        }
        Err(status) => {
            loge!(TAG, "Service discovery failed; status={status} - dropping connection to retry");
            terminate(conn);
        }
    }
}
fn start_service_discovery(conn: u16) {
    logi!(TAG, "Starting service discovery...");
    NUS_SVC_FOUND.store(false, SeqCst);
    let _ = ble::gattc_disc_svc_by_uuid(conn, &NUS_SVC_UUID, ble_on_disc_svc, SESSION_GENERATION.load(SeqCst));
}

fn connect_target(own_addr_type: u8) -> Status {
    ble::gap_connect(own_addr_type, &TARGET_PEER.get(), CONNECT_TIMEOUT_MS)
}
/// Runs on the host task, in order with the connection events.
fn reconnect_on_host() {
    if shutting_down() || !HAS_TARGET_PEER.load(SeqCst) || connected() || !IS_INITIALIZED.load(SeqCst) {
        return;
    }
    if !IS_SYNCED.load(SeqCst) {
        // For example after a controller reset. ble_on_sync connects too, this is
        // only a safety net.
        schedule_reconnect(RECONNECT_SLOW_DELAY_US);
        return;
    }
    logi!(TAG, "Reconnection timer fired, retrying BLE connection...");
    let own_addr_type = match ble::own_addr_type() {
        Ok(kind) => kind,
        Err(rc) => {
            loge!(TAG, "Error determining address type; rc={rc}");
            schedule_reconnect(RECONNECT_SLOW_DELAY_US);
            return;
        }
    };
    if let Err(rc) = connect_target(own_addr_type)
        && rc != err::EALREADY
    {
        // Busy, for example with a scan. Try again, never stall.
        loge!(TAG, "Reconnect connect call failed; rc={rc}");
        schedule_reconnect(RECONNECT_SLOW_DELAY_US);
    }
}
fn on_reconnect_timer() {
    // A lock of its own lets deinit wait for this callback without the sender.
    let Some(_guard) = HOST_QUEUE_MUTEX.try_lock() else { return };
    if !shutting_down() {
        ble::post(reconnect_on_host);
    }
}

struct AdvFields<'a> {
    name: Option<&'a [u8]>,
    uuids128: &'a [u8],
}
/// `ble_hs_adv_parse_fields` of NimBLE, with its error codes: one bad field spoils
/// the whole report.
fn parse_adv_fields(mut data: &[u8]) -> Result<AdvFields<'_>, i32> {
    const EMSGSIZE: i32 = 4;
    let mut fields = AdvFields { name: None, uuids128: &[] };
    while let [len, rest @ ..] = data {
        let len = *len as usize;
        if len == 0 {
            return Err(err::EBADDATA);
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
            return Err(err::EBADDATA);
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
    // As a C string: 31 bytes at most, up to the first zero.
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
    SCAN_CACHE.with(|cache| {
        let known = cache.devices[..cache.count].iter().any(|d| d.val == addr.val);
        if !known && cache.count < cache.devices.len() {
            cache.devices[cache.count] = *addr;
            cache.count += 1;
        }
    });
    if let Some(cb) = CALLBACKS.get().discovery {
        cb(&addr.val, if name.is_empty() { "VESC BLE" } else { &text }, rssi as i32);
    }
}

fn on_notify(conn: u16, attr: u16, data: &[u8]) {
    if !HAS_TARGET_PEER.load(SeqCst) || conn != CONN_HANDLE.load(SeqCst) || attr != NUS_RX_HANDLE.load(SeqCst) {
        return;
    }
    let mut stream = RX_STREAM.lock();
    let RxStream { buf, len, payload } = &mut *stream;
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
                    let peer =
                        ble::gap_conn_find(conn).map_or(Addr { kind: ble::ADDR_RANDOM, val: [0; 6] }, |desc| desc.peer);
                    // The poll task keeps the RSSI fresh. Asking here would block.
                    cb(&peer.val, &payload[..payload_len], peer.kind, CACHED_RSSI.load(SeqCst) as i32);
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

fn on_connect(status: i32, conn: u16) {
    if status != 0 {
        loge!(TAG, "BLE Connection failed; status={status}");
        CONN_HANDLE.store(CONN_HANDLE_NONE, SeqCst);
        schedule_reconnect(RECONNECT_SLOW_DELAY_US);
        return;
    }
    if !HAS_TARGET_PEER.load(SeqCst) {
        terminate(conn);
        return;
    }
    SESSION_GENERATION.fetch_add(1, SeqCst);
    logi!(TAG, "BLE Connected successfully! handle={conn}");
    CONN_HANDLE.store(conn, SeqCst);
    RX_STREAM.lock().len = 0;
    CCCD_SUBSCRIBED.store(false, SeqCst);
    DISCOVERY_COMPLETE.store(false, SeqCst);
    // A slow interval cannot carry the control input: writes would fail and the
    // input would arrive late. 15 to 30 ms, 4 s supervision timeout.
    let params = UpdParams { itvl_min: 12, itvl_max: 24, latency: 0, supervision_timeout: 400 };
    if let Err(rc) = ble::gap_update_params(conn, &params) {
        logw!(TAG, "Conn param update request failed; rc={rc}");
    }
    start_service_discovery(CONN_HANDLE.load(SeqCst));
}

fn ble_gap_event(event: &GapEvent) {
    if shutting_down() {
        return;
    }
    match *event {
        GapEvent::Disc { addr, rssi, data } => on_disc(&addr, rssi, data),
        GapEvent::Connect { status, conn } => on_connect(status, conn),
        GapEvent::DiscComplete => logi!(TAG, "BLE Discovery complete"),
        GapEvent::Disconnect { conn, reason } => {
            if conn != CONN_HANDLE.load(SeqCst) {
                return;
            }
            SESSION_GENERATION.fetch_add(1, SeqCst);
            logi!(TAG, "BLE Disconnected; reason={reason}");
            clear_link();
            RX_STREAM.lock().len = 0;
            schedule_reconnect(RECONNECT_FAST_DELAY_US);
        }
        GapEvent::NotifyRx { conn, attr, data } => on_notify(conn, attr, data),
        GapEvent::Mtu { conn, value } => logi!(TAG, "MTU size updated to {value}; conn_handle={conn}"),
        GapEvent::ConnUpdate { conn, status } => {
            if let Ok(desc) = ble::gap_conn_find(conn) {
                logi!(
                    TAG,
                    "Conn params updated: interval={:.2}ms latency={} timeout={}ms (status={status})",
                    desc.itvl as f64 * 1.25,
                    desc.latency,
                    desc.supervision_timeout as u32 * 10
                );
            }
        }
    }
}
fn clear_link() {
    CONN_HANDLE.store(CONN_HANDLE_NONE, SeqCst);
    NUS_TX_HANDLE.store(0, SeqCst);
    NUS_RX_HANDLE.store(0, SeqCst);
}

fn start_scan() {
    if !IS_INITIALIZED.load(SeqCst) || !IS_SYNCED.load(SeqCst) {
        return;
    }
    let own_addr_type = match ble::own_addr_type() {
        Ok(kind) => kind,
        Err(rc) => return loge!(TAG, "Error determining address type; rc={rc}"),
    };
    // Active, because the names are in the scan responses.
    match ble::gap_disc(own_addr_type) {
        Ok(()) | Err(err::EALREADY) => logi!(TAG, "BLE discovery started successfully"),
        Err(rc) => loge!(TAG, "Error initiating BLE discovery; rc={rc}"),
    }
}
fn stop_scan() {
    match ble::gap_disc_cancel() {
        Ok(()) | Err(err::EALREADY) => logi!(TAG, "BLE discovery stopped"),
        Err(rc) => loge!(TAG, "Failed to cancel BLE scan; rc={rc}"),
    }
}

fn ble_on_sync() {
    if shutting_down() {
        return;
    }
    logi!(TAG, "BLE Host synced");
    IS_SYNCED.store(true, SeqCst);
    let own_addr_type = ble::own_addr_type();
    if let Err(rc) = own_addr_type {
        loge!(TAG, "Failed to ensure address; rc={rc}");
    }
    // A scan or connection may have been requested before the host was ready.
    if CALLBACKS.get().discovery.is_some() {
        start_scan();
    }
    if HAS_TARGET_PEER.load(SeqCst) && !connected() {
        logi!(TAG, "Synced: connecting to deferred target peer...");
        if let Ok(kind) = own_addr_type {
            let _ = connect_target(kind);
        }
    }
}
fn ble_on_reset(reason: i32) {
    loge!(TAG, "BLE host reset; reason={reason}");
    IS_SYNCED.store(false, SeqCst);
    SESSION_GENERATION.fetch_add(1, SeqCst);
    clear_link();
}
fn ble_host_task() {
    logi!(TAG, "BLE Host Task Started");
    ble::run();
}

fn ble_driver_init() -> EspResult {
    if IS_INITIALIZED.load(SeqCst) {
        return if shutting_down() { Err(EspErr::INVALID_STATE) } else { Ok(()) };
    }
    // Let the idle task free the memory of the Wi-Fi tasks.
    task::delay_ms(200);
    logi!(TAG, "Initializing BLE driver...");
    logi!(
        TAG,
        "Free heap: {} bytes (Internal DRAM: {} bytes, Max Block: {} bytes)",
        heap::free_size(Pool::Default),
        heap::free_size(Pool::Internal),
        heap::largest_block(Pool::Internal)
    );
    HOST_STOPPED.store(false, SeqCst);
    IS_SYNCED.store(false, SeqCst);
    HAS_TARGET_PEER.store(false, SeqCst);
    SCAN_CACHE.with(|cache| cache.count = 0);
    clear_link();
    RX_STREAM.lock().len = 0;
    CACHED_RSSI.store(-50, SeqCst);

    let config = ble::Config { sync: ble_on_sync, reset: ble_on_reset, gap: ble_gap_event };
    let mut result = ble::init(config);
    // The controller needs large blocks of internal memory. Right after a Wi-Fi
    // deinit they may not be free yet, so a first failure can pass.
    for attempt in 1..=3 {
        let Err(error) = result else { break };
        logw!(
            TAG,
            "nimble_port_init failed (rc={}); retrying after cleanup delay ({attempt}/3). Internal: {}, Max Block: {}",
            error.0,
            heap::free_size(Pool::Internal),
            heap::largest_block(Pool::Internal)
        );
        task::delay_ms(400);
        result = ble::init(config);
    }
    if let Err(error) = result {
        loge!(
            TAG,
            "Failed to initialize nimble port; rc={}. Free heap: {} (Internal: {}, Max Block: {})",
            error.0,
            heap::free_size(Pool::Default),
            heap::free_size(Pool::Internal),
            heap::largest_block(Pool::Internal)
        );
        return Err(EspErr::FAIL);
    }
    match Timer::new(c"ble_reconnect", on_reconnect_timer) {
        Ok(timer) => *RECONNECT_TIMER.lock() = Some(timer),
        Err(error) => {
            let _ = ble::deinit();
            return Err(error);
        }
    }
    SHUTTING_DOWN.store(false, SeqCst);
    if let Err(error) = ble::start(ble_host_task) {
        // NimBLE ignores this and hangs later.
        SHUTTING_DOWN.store(true, SeqCst);
        *RECONNECT_TIMER.lock() = None;
        let _ = ble::deinit();
        return Err(error);
    }
    RSSI_POLL_SHOULD_EXIT.store(false, SeqCst);
    RSSI_POLL_RUNNING.store(true, SeqCst);
    let config = TaskConfig { name: c"ble_rssi_poll", stack: 4096, priority: 2, core: None };
    let polling = RSSI_POLL_STACK.spawn(config, rssi_poll_task);
    IS_INITIALIZED.store(true, SeqCst);
    if polling.is_err() {
        // Stay initialized, so that the radio session can shut the host down before
        // it tries again.
        RSSI_POLL_RUNNING.store(false, SeqCst);
        SHUTTING_DOWN.store(true, SeqCst);
        return Err(EspErr::NO_MEM);
    }
    Ok(())
}

/// After an error the driver stays initialized and refuses to work. Call it again
/// to continue the shutdown.
fn ble_driver_deinit() -> EspResult {
    if !IS_INITIALIZED.load(SeqCst) {
        return Ok(());
    }
    logi!(TAG, "Deinitializing BLE driver...");
    SHUTTING_DOWN.store(true, SeqCst);
    SESSION_GENERATION.fetch_add(1, SeqCst);
    HAS_TARGET_PEER.store(false, SeqCst);
    stop_reconnect();
    // Wait until the timer callback and the sender are out.
    if HOST_QUEUE_MUTEX.lock_for(1000).is_none() {
        return Err(EspErr::TIMEOUT);
    }
    if TX_MUTEX.lock_for(1000).is_none() {
        loge!(TAG, "BLE sender did not drain; keeping host alive");
        return Err(EspErr::TIMEOUT);
    }
    // While the host still runs, so that a running HCI command can end.
    if RSSI_POLL_RUNNING.load(SeqCst) {
        RSSI_POLL_SHOULD_EXIT.store(true, SeqCst);
        for _ in 0..100 {
            if !RSSI_POLL_RUNNING.load(SeqCst) {
                break;
            }
            task::delay_ms(10);
        }
        if RSSI_POLL_RUNNING.load(SeqCst) {
            loge!(TAG, "RSSI poll task did not exit in time");
            return Err(EspErr::TIMEOUT);
        }
    }
    if !HOST_STOPPED.load(SeqCst) {
        let conn = CONN_HANDLE.load(SeqCst);
        if conn != CONN_HANDLE_NONE {
            terminate(conn);
            task::delay_ms(100);
        }
        if ble::gap_conn_active() {
            logi!(TAG, "Canceling active connection attempt during deinit");
            let _ = ble::gap_conn_cancel();
        }
        let _ = ble::gap_disc_cancel();

        let mut result = ble::stop();
        for _ in 1..3 {
            let Err(rc) = result else { break };
            logw!(TAG, "nimble_port_stop failed ({rc}), retrying");
            task::delay_ms(100);
            result = ble::stop();
        }
        if result.is_err() {
            loge!(TAG, "nimble_port_stop failed: {}; refusing WiFi handoff", code(result));
            return Err(EspErr::FAIL);
        }
        HOST_STOPPED.store(true, SeqCst);
    }
    ble::deinit().inspect_err(|error| loge!(TAG, "nimble_port_deinit failed: {error}"))?;

    // Only now, when no event can arm it any more.
    *RECONNECT_TIMER.lock() = None;
    clear_link();
    RX_STREAM.lock().len = 0;
    HAS_TARGET_PEER.store(false, SeqCst);
    IS_INITIALIZED.store(false, SeqCst);
    IS_SYNCED.store(false, SeqCst);
    Ok(())
}

/// Frames the payload and writes it in parts of the MTU.
fn ble_send_locked(data: &[u8]) -> EspResult {
    let generation = SESSION_GENERATION.load(SeqCst);
    let conn = CONN_HANDLE.load(SeqCst);
    let attr = NUS_TX_HANDLE.load(SeqCst);
    if conn == CONN_HANDLE_NONE || attr == 0 {
        logd!(TAG, "ble_driver_send failed: ble_conn_handle={conn}, nus_tx_handle={attr}");
        return Err(EspErr::INVALID_STATE);
    }
    let mut wrapped = [0; 128];
    let wrapped_len = comms_write_headers(&mut wrapped, data, CommsType::Ble);
    if wrapped_len == 0 {
        return Err(EspErr::INVALID_SIZE);
    }
    let mut packet = [0; 128 + 6];
    let len = vesc_wrap_packet(&wrapped[..wrapped_len], &mut packet);
    if len == 0 {
        return Err(EspErr::FAIL);
    }
    let same_link =
        || !shutting_down() && generation == SESSION_GENERATION.load(SeqCst) && conn == CONN_HANDLE.load(SeqCst);
    // An ATT write has a header of 3 bytes.
    let mtu = ble::att_mtu(conn);
    let max_payload = if mtu > 3 { mtu as usize - 3 } else { 20 };
    for chunk in packet[..len].chunks(max_payload) {
        if !same_link() {
            return Err(EspErr::INVALID_STATE);
        }
        if let Err(rc) = ble::gattc_write_no_rsp(conn, attr, chunk) {
            // The connection events own the link state. This failed write may be
            // older than a new link, so change nothing.
            logw!(TAG, "ble_gattc_write_no_rsp_flat chunk failed; rc={rc}");
            return Err(EspErr::FAIL);
        }
    }
    if same_link() { Ok(()) } else { Err(EspErr::INVALID_STATE) }
}
fn ble_driver_send(peer: &Mac, data: &[u8]) -> EspResult {
    // Never wait for the host task: it sends the connection-init packet itself.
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

    // The address type is known from the scan or saved as the channel.
    let scanned =
        SCAN_CACHE.with(|cache| cache.devices[..cache.count].iter().find(|d| d.val == *peer).map(|device| device.kind));
    let kind = scanned.unwrap_or(match channel & 0x7f {
        saved @ 0..=1 => saved,
        _ => ble::ADDR_PUBLIC,
    });
    TARGET_PEER.set(Addr { kind, val: *peer });
    HAS_TARGET_PEER.store(true, SeqCst);

    let conn = CONN_HANDLE.load(SeqCst);
    if conn != CONN_HANDLE_NONE && ble::gap_conn_find(conn).is_ok_and(|desc| desc.peer.val == *peer) {
        if ble_is_connected() {
            logi!(TAG, "Already connected to peer");
        } else {
            // The setup failed earlier. The disconnect event starts it again.
            logw!(TAG, "Connected to peer but NUS not ready - restarting link");
            terminate(conn);
        }
        return Ok(());
    }
    if !IS_SYNCED.load(SeqCst) {
        logi!(TAG, "BLE Host not synced yet, connection deferred");
        return Ok(());
    }
    let own_addr_type = ble::own_addr_type().map_err(|rc| {
        loge!(TAG, "Error determining address type; rc={rc}");
        EspErr::FAIL
    })?;
    match connect_target(own_addr_type) {
        Ok(()) | Err(err::EALREADY) => Ok(()),
        Err(rc) => {
            loge!(TAG, "Failed to connect; rc={rc}");
            Err(EspErr::FAIL)
        }
    }
}
fn ble_driver_disconnect_peer() {
    logi!(TAG, "BLE disconnecting peer");
    HAS_TARGET_PEER.store(false, SeqCst);
    SESSION_GENERATION.fetch_add(1, SeqCst);
    stop_reconnect();
    let conn = CONN_HANDLE.load(SeqCst);
    if conn != CONN_HANDLE_NONE {
        terminate(conn);
    }
    if ble::gap_conn_active() {
        logi!(TAG, "Canceling active connection attempt");
        let _ = ble::gap_conn_cancel();
    }
}

pub struct BleDriver;
pub static BLE_DRIVER: BleDriver = BleDriver;

impl CommsDriver for BleDriver {
    fn comms_type(&self) -> CommsType {
        CommsType::Ble
    }
    fn name(&self) -> &'static str {
        "BLE"
    }
    fn init(&self) -> EspResult {
        ble_driver_init()
    }
    fn deinit(&self) -> EspResult {
        ble_driver_deinit()
    }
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
        HAS_TARGET_PEER.load(SeqCst) && TARGET_PEER.get().val == *peer
    }
    /// The address type, with bit 7 set.
    fn get_peer_channel(&self, peer: &Mac) -> u8 {
        (if self.peer_exists(peer) { TARGET_PEER.get().kind } else { ble::ADDR_RANDOM }) | 0x80
    }
    fn set_channel(&self, _channel: u8) -> EspResult {
        Ok(())
    }
}

pub fn ble_is_connected() -> bool {
    connected() && NUS_TX_HANDLE.load(SeqCst) != 0
}
