//! Bluetooth LE central, same functions as [`ble_host`](crate::ble_host). This
//! fake has no task and no protocol: a test reads the calls, chooses the results
//! and delivers the events with [`fake::gap`] and [`fake::sync`].
use crate::EspResult;
pub use crate::ble_host::{
    ADDR_PUBLIC, ADDR_RANDOM, Addr, CONN_HANDLE_NONE, Chr, ChrCb, Config, ConnDesc, GapEvent, REM_USER_CONN_TERM,
    Status, Svc, SvcCb, UpdParams, WriteCb, err,
};
use alloc::vec::Vec;
use fake::{Call, call, with};
use std::sync::Mutex;

pub fn init(config: Config) -> EspResult {
    with(|s| s.config = Some(config));
    call(Call::Init).map_err(crate::EspErr)
}
pub fn deinit() -> EspResult {
    call(Call::Deinit).map_err(crate::EspErr)
}
/// The fake runs `body` at once, on the calling thread.
pub fn start(body: fn()) -> EspResult {
    call(Call::Start).map_err(crate::EspErr)?;
    body();
    Ok(())
}
pub fn stop() -> Status {
    call(Call::Stop)
}
pub fn run() {}
pub fn post(f: fn()) {
    let _ = call(Call::Post);
    with(|s| s.posted = Some(f));
}
pub fn own_addr_type() -> Status<u8> {
    Ok(ADDR_PUBLIC)
}
pub fn gap_disc(_own_addr_type: u8) -> Status {
    call(Call::Disc)?;
    with(|s| s.discovering = true);
    Ok(())
}
pub fn gap_disc_cancel() -> Status {
    call(Call::DiscCancel)?;
    if with(|s| core::mem::take(&mut s.discovering)) { Ok(()) } else { Err(err::EALREADY) }
}
pub fn gap_connect(_own_addr_type: u8, peer: &Addr, duration_ms: u32) -> Status {
    call(Call::Connect(*peer, duration_ms))?;
    with(|s| s.connecting = true);
    Ok(())
}
pub fn gap_conn_active() -> bool {
    with(|s| s.connecting)
}
pub fn gap_conn_cancel() -> Status {
    call(Call::ConnCancel)?;
    with(|s| s.connecting = false);
    Ok(())
}
pub fn gap_terminate(conn: u16, reason: u8) -> Status {
    call(Call::Terminate(conn, reason))
}
pub fn gap_update_params(conn: u16, params: &UpdParams) -> Status {
    call(Call::UpdateParams(conn, *params))
}
pub fn gap_conn_rssi(_conn: u16) -> Status<i8> {
    call(Call::Rssi)?;
    let hook = with(|s| s.rssi_hook);
    if let Some(hook) = hook {
        hook();
    }
    Ok(with(|s| s.rssi))
}
pub fn gap_conn_find(conn: u16) -> Status<ConnDesc> {
    with(|s| s.conns.iter().find(|c| c.0 == conn).map(|c| c.1).ok_or(err::ENOTCONN))
}
pub fn att_mtu(_conn: u16) -> u16 {
    with(|s| s.mtu)
}
pub fn gattc_disc_svc_by_uuid(conn: u16, uuid: &[u8; 16], cb: SvcCb, arg: u32) -> Status {
    with(|s| s.svc = Some((cb, arg)));
    call(Call::DiscSvc(conn, *uuid))
}
pub fn gattc_disc_all_chrs(conn: u16, svc: &Svc, cb: ChrCb, arg: u32) -> Status {
    with(|s| s.chrs = Some((cb, arg)));
    call(Call::DiscChrs(conn, *svc))
}
pub fn gattc_write(conn: u16, attr: u16, data: &[u8], cb: WriteCb, arg: u32) -> Status {
    with(|s| s.write = Some((cb, arg)));
    call(Call::Write(conn, attr, data.to_vec()))
}
pub fn gattc_write_no_rsp(conn: u16, attr: u16, data: &[u8]) -> Status {
    let hook = with(|s| {
        s.writes.push((conn, attr, data.to_vec()));
        s.write_hook
    });
    // Without the lock, so that the hook can call this module again.
    hook.map_or(Ok(()), |hook| hook(conn, attr, data))
}

pub mod fake {
    use super::*;
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum Call {
        Init,
        Deinit,
        Start,
        Stop,
        Post,
        Disc,
        DiscCancel,
        Connect(Addr, u32),
        ConnCancel,
        Terminate(u16, u8),
        UpdateParams(u16, UpdParams),
        Rssi,
        DiscSvc(u16, [u8; 16]),
        DiscChrs(u16, Svc),
        Write(u16, u16, Vec<u8>),
    }
    /// Stands in for `gattc_write_no_rsp`.
    pub type WriteHook = fn(u16, u16, &[u8]) -> Status;
    pub struct State {
        pub config: Option<Config>,
        /// Every call since the last reset, also the failed ones.
        pub calls: Vec<Call>,
        /// Next results of a call, used up one by one.
        pub fail: Vec<(Call, i32)>,
        pub writes: Vec<(u16, u16, Vec<u8>)>,
        pub write_hook: Option<WriteHook>,
        pub posted: Option<fn()>,
        pub discovering: bool,
        pub connecting: bool,
        pub conns: Vec<(u16, ConnDesc)>,
        pub mtu: u16,
        pub rssi: i8,
        /// Runs in `gap_conn_rssi`, which may block.
        pub rssi_hook: Option<fn()>,
        pub svc: Option<(SvcCb, u32)>,
        pub chrs: Option<(ChrCb, u32)>,
        pub write: Option<(WriteCb, u32)>,
    }
    const NEW: State = State {
        config: None,
        calls: Vec::new(),
        fail: Vec::new(),
        writes: Vec::new(),
        write_hook: None,
        posted: None,
        discovering: false,
        connecting: false,
        conns: Vec::new(),
        mtu: 23,
        rssi: -60,
        rssi_hook: None,
        svc: None,
        chrs: None,
        write: None,
    };
    static STATE: Mutex<State> = Mutex::new(NEW);

    pub fn reset() {
        with(|s| *s = NEW);
    }
    /// Reads or changes the fake.
    pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(super) fn call(call: Call) -> Status {
        with(|s| {
            let fail = s.fail.iter().position(|f| f.0 == call).map(|at| s.fail.remove(at).1);
            s.calls.push(call);
            fail.map_or(Ok(()), Err)
        })
    }
    pub fn count(call: &Call) -> usize {
        with(|s| s.calls.iter().filter(|c| *c == call).count())
    }
    /// Delivers an event on the calling thread and updates the fake's state.
    pub fn gap(event: &GapEvent) {
        let config = with(|s| {
            match *event {
                GapEvent::Connect { .. } => s.connecting = false,
                GapEvent::Disconnect { conn, .. } => s.conns.retain(|c| c.0 != conn),
                _ => {}
            }
            s.config
        });
        (config.expect("not initialized").gap)(event);
    }
    pub fn sync() {
        let config = with(|s| s.config);
        (config.expect("not initialized").sync)();
    }
    /// Runs the function given to `post`, if any.
    pub fn run_posted() -> bool {
        let posted = with(|s| s.posted.take());
        posted.map(|f| f()).is_some()
    }
}
