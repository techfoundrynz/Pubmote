//! The Wi-Fi station on top of `wifi_core`: scan, join and network frames. No call
//! here waits for the radio. What happens comes later as a [`StationEvent`].
use crate::{
    EspErr, EspResult,
    types::{ApRecord, StationEvent},
};
use alloc::vec::Vec;
use core::task::{Context, Poll, Waker};
use embassy_net_driver::{Capabilities, Driver, HardwareAddress, LinkState, RxToken, TxToken};
use std::{
    collections::VecDeque,
    string::{String, ToString},
    sync::Mutex,
};

/// The network driver of the station. Only one can exist. It stays valid when the
/// Wi-Fi driver goes away and comes back.
pub fn interface() -> Option<Interface> {
    fake::with(|s| !core::mem::replace(&mut s.interface_taken, true)).then_some(Interface { side: 0 })
}

/// The events of the driver from now on. Take a new one after each
/// `wifi_core::init`, drop it before `deinit`, and always read it: the queue is
/// short.
pub struct Events(());
pub fn events() -> EspResult<Events> {
    if !super::wifi_core::is_init() {
        return Err(EspErr::WIFI_NOT_INIT);
    }
    fake::with(|s| s.events.clear());
    Ok(Events(()))
}
impl Events {
    pub async fn next(&mut self) -> StationEvent {
        core::future::poll_fn(|cx| {
            fake::with(|s| match s.events.pop_front() {
                Some(event) => Poll::Ready(event),
                None => {
                    s.event_waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
        })
        .await
    }
}

/// `esp_wifi_scan_start` with the default settings: every channel, about 2 s. Ends with `ScanDone`.
pub fn scan_start() -> EspResult {
    fake::call(fake::Call::ScanStart)
}
/// Ends a running scan early, also with `ScanDone`.
pub fn scan_stop() -> EspResult {
    fake::call(fake::Call::ScanStop)
}
/// The first `max` access points of the last scan.
pub fn scan_records(max: usize) -> EspResult<Vec<ApRecord>> {
    fake::call(fake::Call::ScanRecords(max))?;
    fake::with(|s| Ok(s.records.iter().take(max).copied().collect()))
}
/// Frees the scan result in the driver. Needed after every scan.
pub fn clear_ap_list() -> EspResult {
    fake::call(fake::Call::ClearApList)
}
/// For the next `connect`. With a password only networks with WPA2 or better count.
pub fn set_config(ssid: &str, password: &str) -> EspResult {
    if ssid.len() > 32 || password.len() > 64 {
        return Err(EspErr::INVALID_ARG);
    }
    fake::call(fake::Call::SetConfig(ssid.to_string(), password.to_string()))
}
/// One try. Ends with an address from DHCP or with `Disconnected`.
pub fn connect() -> EspResult {
    fake::call(fake::Call::Connect)
}
pub fn disconnect() -> EspResult {
    fake::call(fake::Call::Disconnect)
}
/// Signal strength of the network that we are connected to.
pub fn rssi() -> EspResult<i8> {
    fake::with(|s| s.rssi.ok_or(EspErr::WIFI_NOT_CONNECT))
}

/// One end of a cable. The other end is [`fake::other_end`].
pub struct Interface {
    side: usize,
}
pub struct Frame(Vec<u8>);
pub struct Sender(usize);
impl RxToken for Frame {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(mut self, f: F) -> R {
        f(&mut self.0)
    }
}
impl TxToken for Sender {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut frame = std::vec![0; len];
        let result = f(&mut frame);
        fake::with(|s| {
            if s.link {
                s.frames[1 - self.0].push_back(frame);
            }
            s.wake_lan();
        });
        result
    }
}
impl Driver for Interface {
    type RxToken<'a> = Frame;
    type TxToken<'a> = Sender;
    fn receive(&mut self, cx: &mut Context) -> Option<(Frame, Sender)> {
        fake::with(|s| {
            s.lan_wakers[self.side] = Some(cx.waker().clone());
            s.frames[self.side].pop_front().map(|frame| (Frame(frame), Sender(self.side)))
        })
    }
    fn transmit(&mut self, _: &mut Context) -> Option<Sender> {
        fake::with(|s| s.link).then_some(Sender(self.side))
    }
    fn link_state(&mut self, cx: &mut Context) -> LinkState {
        fake::with(|s| {
            s.lan_wakers[self.side] = Some(cx.waker().clone());
            if s.link { LinkState::Up } else { LinkState::Down }
        })
    }
    fn capabilities(&self) -> Capabilities {
        let mut capabilities = Capabilities::default();
        capabilities.max_transmission_unit = 1514;
        capabilities
    }
    fn hardware_address(&self) -> HardwareAddress {
        HardwareAddress::Ethernet([2, 0, 0, 0, 0, self.side as u8 + 1])
    }
}

pub mod fake {
    use super::*;
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum Call {
        ScanStart,
        ScanStop,
        ScanRecords(usize),
        ClearApList,
        SetConfig(String, String),
        Connect,
        Disconnect,
    }
    #[derive(Default)]
    pub struct State {
        /// Every call since the last reset, also the failed ones.
        pub calls: Vec<Call>,
        /// Calls that fail, until removed.
        pub fail: Vec<(Call, EspErr)>,
        pub records: Vec<ApRecord>,
        /// `None` while not connected.
        pub rssi: Option<i8>,
        pub(super) events: VecDeque<StationEvent>,
        pub(super) event_waker: Option<Waker>,
        pub(super) interface_taken: bool,
        pub(super) link: bool,
        pub(super) frames: [VecDeque<Vec<u8>>; 2],
        pub(super) lan_wakers: [Option<Waker>; 2],
    }
    impl State {
        pub(super) fn wake_lan(&mut self) {
            self.lan_wakers.iter_mut().filter_map(Option::take).for_each(Waker::wake);
        }
    }
    static STATE: Mutex<Option<State>> = Mutex::new(None);

    pub fn reset() {
        let old = STATE.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(old);
    }
    /// Reads or changes the fake driver.
    pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
    }
    pub(super) fn call(call: Call) -> EspResult {
        with(|s| {
            let result = s.fail.iter().find(|f| f.0 == call).map_or(Ok(()), |f| Err(f.1));
            s.calls.push(call);
            result
        })
    }
    pub fn emit(event: StationEvent) {
        with(|s| {
            s.events.push_back(event);
            if let Some(waker) = s.event_waker.take() {
                waker.wake();
            }
        });
    }
    /// The access point has let the station in, or has thrown it out.
    pub fn set_link(up: bool) {
        with(|s| {
            s.link = up;
            s.wake_lan();
        });
    }
    /// The network side of the station, for a router in a test.
    pub fn other_end() -> Interface {
        Interface { side: 1 }
    }
}
