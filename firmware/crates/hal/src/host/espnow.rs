//! ESP-NOW frames. The Wi-Fi driver must be up, see
//! [`wifi_core`](super::wifi_core).
use crate::{EspErr, EspResult};
use alloc::vec::Vec;
use std::sync::Mutex;

/// Longest frame.
pub const MAX_DATA_LEN: usize = 250;
/// Source, data, channel and RSSI. Runs on the Wi-Fi task and must not block.
pub type RecvCb = fn(&[u8; 6], &[u8], u8, i32);
/// Receiver, and whether it acknowledged the frame. Runs on the Wi-Fi task.
pub type SendCb = fn(&[u8; 6], bool);

pub fn init() -> EspResult {
    fake::call("init")?;
    fake::with(|s| s.ready = true);
    Ok(())
}
/// Also forgets all peers. `ESPNOW_NOT_INIT` if it was not up.
pub fn deinit() -> EspResult {
    fake::call("deinit")?;
    fake::with(|s| {
        s.peers.clear();
        if core::mem::take(&mut s.ready) { Ok(()) } else { Err(EspErr::ESPNOW_NOT_INIT) }
    })
}
pub fn register_recv_cb(cb: Option<RecvCb>) -> EspResult {
    fake::call("register_recv_cb")?;
    fake::with(|s| s.recv = cb);
    Ok(())
}
pub fn register_send_cb(cb: Option<SendCb>) -> EspResult {
    fake::call("register_send_cb")?;
    fake::with(|s| s.send = cb);
    Ok(())
}
/// Queues a frame for a known peer. The result comes with the send callback.
pub fn send(peer: &[u8; 6], data: &[u8]) -> EspResult {
    let result = if fake::with(|s| !s.ready) {
        Err(EspErr::ESPNOW_NOT_INIT)
    } else if !is_peer_exist(peer) {
        Err(EspErr::ESPNOW_NOT_FOUND)
    } else {
        fake::call("send")
    };
    if result.is_ok() {
        fake::with(|s| s.sent.push((*peer, data.to_vec())));
    }
    fake::record(fake::Event::Send { to: *peer, data: data.to_vec(), result });
    if let Some(hook) = fake::with(|s| s.on_send) {
        hook(data);
    }
    if result.is_ok() && !fake::with(|s| s.weak_link) {
        fake::send_done(peer, true);
    }
    result
}
/// Adds an unencrypted peer. Channel 0 is the current channel.
pub fn add_peer(peer: &[u8; 6], channel: u8) -> EspResult {
    fake::call("add_peer")?;
    fake::with(|s| {
        if !s.ready {
            return Err(EspErr::ESPNOW_NOT_INIT);
        }
        if s.peers.iter().any(|p| p.0 == *peer) {
            return Err(EspErr::ESPNOW_EXIST);
        }
        s.peers.push((*peer, channel));
        Ok(())
    })?;
    fake::record(fake::Event::AddPeer { peer: *peer, channel });
    Ok(())
}
pub fn del_peer(peer: &[u8; 6]) -> EspResult {
    fake::call("del_peer")?;
    fake::with(|s| {
        let at = s.peers.iter().position(|p| p.0 == *peer).ok_or(EspErr::ESPNOW_NOT_FOUND)?;
        s.peers.remove(at);
        Ok(())
    })?;
    fake::record(fake::Event::DelPeer { peer: *peer });
    Ok(())
}
pub fn is_peer_exist(peer: &[u8; 6]) -> bool {
    fake::with(|s| s.peers.iter().any(|p| p.0 == *peer))
}
pub fn peer_channel(peer: &[u8; 6]) -> EspResult<u8> {
    fake::with(|s| s.peers.iter().find(|p| p.0 == *peer).map(|p| p.1).ok_or(EspErr::ESPNOW_NOT_FOUND))
}

pub mod fake {
    use super::*;
    /// A call that reached the radio, for comparing timelines.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum Event {
        Send { to: [u8; 6], data: Vec<u8>, result: EspResult },
        AddPeer { peer: [u8; 6], channel: u8 },
        DelPeer { peer: [u8; 6] },
        SetChannel { channel: u8, result: EspResult },
    }
    pub struct State {
        pub ready: bool,
        /// Address and channel.
        pub peers: Vec<([u8; 6], u8)>,
        pub sent: Vec<([u8; 6], Vec<u8>)>,
        /// Function names of every call since the last reset, also the failed ones.
        pub calls: Vec<&'static str>,
        /// Time in ms and what happened.
        pub events: Vec<(i64, Event)>,
        /// Called for each frame, after its result is known.
        pub on_send: Option<fn(&[u8])>,
        /// Frames stay in the driver until [`send_done`].
        pub weak_link: bool,
        /// Functions that fail, until removed.
        pub fail: Vec<(&'static str, EspErr)>,
        pub(super) recv: Option<RecvCb>,
        pub(super) send: Option<SendCb>,
    }
    const NEW: State = State {
        ready: false,
        peers: Vec::new(),
        sent: Vec::new(),
        calls: Vec::new(),
        events: Vec::new(),
        on_send: None,
        weak_link: false,
        fail: Vec::new(),
        recv: None,
        send: None,
    };
    static STATE: Mutex<State> = Mutex::new(NEW);

    pub fn reset() {
        with(|s| *s = NEW);
    }
    /// Reads or changes the fake driver.
    pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(super) fn call(name: &'static str) -> EspResult {
        with(|s| {
            s.calls.push(name);
            s.fail.iter().find(|f| f.0 == name).map_or(Ok(()), |f| Err(f.1))
        })
    }
    pub(in crate::host) fn record(event: Event) {
        with(|s| s.events.push((crate::time::now_ms(), event)));
    }
    /// Delivers a frame on the calling thread. False without a callback.
    pub fn receive(from: &[u8; 6], data: &[u8], channel: u8, rssi: i32) -> bool {
        let cb = with(|s| s.recv);
        cb.map(|cb| cb(from, data, channel, rssi)).is_some()
    }
    /// Reports the result of a sent frame.
    pub fn send_done(to: &[u8; 6], success: bool) -> bool {
        let cb = with(|s| s.send);
        cb.map(|cb| cb(to, success)).is_some()
    }
}
