//! The Wi-Fi station of the updater: who has the radio, when to retry and when to give up. Decides only. The caller
//! runs the [`Action`]s in order and reports what the driver says. Times are in ms.
use alloc::{collections::VecDeque, string::String, vec::Vec};

/// Tries after the first one.
pub const MAX_RETRIES: u32 = 5;
/// A join ends after this many tries in which the password did not work. One can also fail because of a weak signal.
const MAX_WRONG_PASSWORDS: u32 = 2;
pub const RECONNECT_DELAY_MS: i64 = 5000;
/// More access points of a scan are left out.
pub const MAX_SCAN_RECORDS: usize = 40;
const JOIN_LIMIT_MS: i64 = 30_000;
/// How long a join waits for a running scan, and how long a stop waits for either.
const RADIO_LIMIT_MS: i64 = 1000;
const STOP_SCAN_EVERY_MS: i64 = 10;
/// A scan takes about 2 s. After this time the driver has lost it, and waiting would never end.
const SCAN_LIMIT_MS: i64 = 20_000;

c_enum! { pub enum WifiState { Disconnected = 0, Connecting = 1, Connected = 2, Reconnecting = 3, } }
impl WifiState {
    pub fn name(self) -> &'static str {
        match self {
            WifiState::Disconnected => "DISCONNECTED",
            WifiState::Connecting => "CONNECTING",
            WifiState::Connected => "CONNECTED",
            WifiState::Reconnecting => "RECONNECTING",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WifiError {
    NotInit,
    /// Another scan or join has the radio.
    Busy,
    /// Also for a cancelled join.
    Timeout,
    ScanTimeout,
    InvalidArg,
    /// The access point refused all tries.
    Refused,
    WrongPassword,
    /// An error code of the driver.
    Driver(i32),
}
/// What a [`Action::Done`] belongs to. At most one of each runs at a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    Scan,
    Join,
    Power,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Action {
    /// Answer with [`Wifi::started`].
    PowerUp(u32),
    /// Answer with [`Wifi::stopped`].
    PowerDown(u32),
    /// On an error call [`Wifi::scan_failed`].
    StartScan,
    StopScan,
    /// Read the records, free them in the driver, and finish the scan.
    ReadScan(u32),
    ClearScan,
    /// Set the credentials and connect. On an error call [`Wifi::join_failed`].
    Join {
        ssid: String,
        password: String,
    },
    /// Connect again, for the n-th time.
    Retry(u32),
    Reconnect {
        ssid: String,
    },
    Disconnect,
    Done(Operation, u32, Result<(), WifiError>),
    /// Only for the log.
    Note(Note),
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Note {
    ConnectionLost,
    GaveUp { will_retry: bool },
    InvalidCredentials,
    Joined { ssid: String },
    JoinFailed { ssid: String },
    JoinTimedOut,
    JoinCancelled,
}

/// Who has the radio. One at a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Radio {
    Free,
    Power,
    Scan { id: u32, until: i64 },
    Join { id: u32, until: i64 },
}
/// A join that waits for the radio.
struct WaitingJoin {
    id: u32,
    ssid: String,
    password: String,
    until: i64,
    next_stop: i64,
}

pub struct Wifi {
    up: bool,
    state: WifiState,
    auto_reconnect: bool,
    radio: Radio,
    waiting: Option<WaitingJoin>,
    /// A stop that waits for the radio: its number and time limit.
    stopping: Option<(u32, i64)>,
    /// Network to reconnect to. The driver keeps the password.
    ssid: String,
    retries: u32,
    wrong_passwords: u32,
    reconnect_at: Option<i64>,
    /// The join that made the current connection.
    joined: Option<u32>,
    last_id: u32,
    actions: VecDeque<Action>,
}
impl Wifi {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Wifi {
            up: false,
            state: WifiState::Disconnected,
            auto_reconnect: true,
            radio: Radio::Free,
            waiting: None,
            stopping: None,
            ssid: String::new(),
            retries: 0,
            wrong_passwords: 0,
            reconnect_at: None,
            joined: None,
            last_id: 0,
            actions: VecDeque::new(),
        }
    }
    pub fn is_up(&self) -> bool {
        self.up
    }
    pub fn state(&self) -> WifiState {
        self.state
    }
    pub fn auto_reconnect(&self) -> bool {
        self.auto_reconnect
    }
    pub fn next_action(&mut self) -> Option<Action> {
        self.actions.pop_front()
    }
    /// When to call [`Wifi::tick`] next.
    pub fn deadline(&self) -> Option<i64> {
        let radio = match self.radio {
            Radio::Scan { until, .. } | Radio::Join { until, .. } => Some(until),
            Radio::Free | Radio::Power => None,
        };
        let waiting = self.waiting.as_ref().map(|w| w.next_stop.min(w.until));
        [radio, waiting, self.stopping.map(|s| s.1), self.reconnect_at].into_iter().flatten().min()
    }

    /// Starts the station. `None` if it is up already. The number is the one in `Done`; so for all requests.
    pub fn start(&mut self) -> Result<Option<u32>, WifiError> {
        if self.up {
            return Ok(None);
        }
        if self.radio != Radio::Free {
            return Err(WifiError::Busy);
        }
        let id = self.new_id();
        self.radio = Radio::Power;
        self.actions.push_back(Action::PowerUp(id));
        Ok(Some(id))
    }
    pub fn started(&mut self, id: u32, result: Result<(), WifiError>, now: i64) {
        if result.is_ok() {
            self.up = true;
            self.auto_reconnect = true;
        }
        self.power_done(id, result, now);
    }
    /// Stops the station. Waits for a running scan or join, but does not end it. `None` if it is down already.
    pub fn stop(&mut self, now: i64) -> Result<Option<u32>, WifiError> {
        if !self.up {
            return Ok(None);
        }
        if self.stopping.is_some() || self.radio == Radio::Power {
            return Err(WifiError::Busy);
        }
        let id = self.new_id();
        self.stopping = Some((id, now + RADIO_LIMIT_MS));
        self.use_radio(now);
        Ok(Some(id))
    }
    /// After an error the station still counts as up, so that the caller can try again.
    pub fn stopped(&mut self, id: u32, result: Result<(), WifiError>, now: i64) {
        if result.is_ok() {
            self.up = false;
        }
        self.power_done(id, result, now);
    }
    fn power_done(&mut self, id: u32, result: Result<(), WifiError>, now: i64) {
        self.state = WifiState::Disconnected;
        self.done(Operation::Power, id, result);
        self.free_radio(now);
    }

    /// Looks for networks. [`WifiError::Busy`] while another scan or a join runs or waits.
    pub fn scan(&mut self, now: i64) -> Result<u32, WifiError> {
        if !self.up {
            return Err(WifiError::NotInit);
        }
        let joining = matches!(self.state, WifiState::Connecting | WifiState::Reconnecting);
        if self.radio != Radio::Free || self.waiting.is_some() || joining {
            return Err(WifiError::Busy);
        }
        let id = self.new_id();
        self.radio = Radio::Scan { id, until: now + SCAN_LIMIT_MS };
        self.actions.push_back(Action::StartScan);
        Ok(id)
    }
    /// The driver did not start the scan.
    pub fn scan_failed(&mut self, error: WifiError, now: i64) {
        self.end_scan(Some(error), now);
    }
    /// The driver has finished the scan, or stopped it.
    pub fn scan_done(&mut self, now: i64) {
        // A join has come in, so the scan was cut short.
        self.end_scan(self.waiting.is_some().then_some(WifiError::Busy), now);
    }
    fn end_scan(&mut self, error: Option<WifiError>, now: i64) {
        let Radio::Scan { id, .. } = self.radio else { return };
        match error {
            None => self.actions.push_back(Action::ReadScan(id)),
            Some(error) => {
                self.actions.push_back(Action::ClearScan);
                self.done(Operation::Scan, id, Err(error));
            }
        }
        self.free_radio(now);
    }

    /// Connects to a network. Stops a running scan. An empty password means an open network.
    pub fn join(&mut self, ssid: &str, password: &str, now: i64) -> Result<u32, WifiError> {
        if !self.up {
            return Err(WifiError::NotInit);
        }
        if self.waiting.is_some() || matches!(self.radio, Radio::Join { .. }) {
            return Err(WifiError::Busy);
        }
        let id = self.new_id();
        self.waiting = Some(WaitingJoin {
            id,
            ssid: ssid.into(),
            password: password.into(),
            until: now + RADIO_LIMIT_MS,
            next_stop: now,
        });
        self.use_radio(now);
        self.tick(now);
        Ok(id)
    }
    /// The driver refused the credentials or the connect call.
    pub fn join_failed(&mut self, error: WifiError, now: i64) {
        self.end_join(None, error, now);
    }
    /// Nobody waits for this join any more. Also ends a connection that it made just before.
    pub fn cancel_join(&mut self, id: u32, now: i64) {
        if self.waiting.as_ref().is_some_and(|w| w.id == id) {
            self.waiting = None;
        } else if matches!(self.radio, Radio::Join { id: running, .. } if running == id) {
            self.end_join(Some(Note::JoinCancelled), WifiError::Timeout, now);
        } else if self.joined == Some(id) {
            self.abandon();
        }
    }
    fn start_join(&mut self, join: WaitingJoin, now: i64) {
        let WaitingJoin { id, ssid, password, .. } = join;
        if !self.up {
            return self.done(Operation::Join, id, Err(WifiError::NotInit));
        }
        self.radio = Radio::Join { id, until: now + JOIN_LIMIT_MS };
        if !(1..=32).contains(&ssid.len()) || password.len() > 64 {
            return self.end_join(Some(Note::InvalidCredentials), WifiError::InvalidArg, now);
        }
        self.ssid.clone_from(&ssid);
        self.joined = None;
        self.retries = 0;
        self.wrong_passwords = 0;
        self.state = WifiState::Connecting;
        self.actions.push_back(Action::Join { ssid, password });
    }
    fn end_join(&mut self, note: Option<Note>, error: WifiError, now: i64) {
        let Radio::Join { id, .. } = self.radio else { return };
        self.actions.extend(note.map(Action::Note));
        self.abandon();
        self.done(Operation::Join, id, Err(error));
        self.free_radio(now);
    }
    /// Neither the driver nor the timer may bring the join back to life.
    fn abandon(&mut self) {
        self.state = WifiState::Disconnected;
        self.reconnect_at = None;
        self.joined = None;
        self.actions.push_back(Action::Disconnect);
    }

    /// The user wants no connection any more. Call it before the driver call. Also forgets the network.
    pub fn disconnect(&mut self) {
        self.forget();
        self.state = WifiState::Disconnected;
    }
    fn forget(&mut self) {
        self.reconnect_at = None;
        self.joined = None;
        self.ssid.clear();
    }
    pub fn set_auto_reconnect(&mut self, enable: bool) {
        self.auto_reconnect = enable;
        if !enable {
            self.reconnect_at = None;
            if self.state == WifiState::Reconnecting {
                self.state = WifiState::Disconnected;
            }
        }
    }

    /// The driver says that the connection is lost, or that a try has failed. `reason` is its number.
    pub fn lost(&mut self, reason: u16, now: i64) {
        self.wrong_passwords += is_wrong_password(reason) as u32;
        let reconnect = self.auto_reconnect && !self.ssid.is_empty();
        match self.state {
            WifiState::Disconnected => {}
            WifiState::Connecting
                if matches!(self.radio, Radio::Join { .. }) && self.wrong_passwords >= MAX_WRONG_PASSWORDS =>
            {
                self.end_join(Some(Note::JoinFailed { ssid: self.ssid.clone() }), WifiError::WrongPassword, now);
            }
            WifiState::Connected => {
                if reconnect {
                    self.actions.push_back(Action::Note(Note::ConnectionLost));
                }
                self.reconnect_later(reconnect, now);
            }
            WifiState::Connecting | WifiState::Reconnecting if self.retries < MAX_RETRIES => {
                self.retries += 1;
                self.actions.push_back(Action::Retry(self.retries));
            }
            WifiState::Connecting | WifiState::Reconnecting => {
                self.actions.push_back(Action::Note(Note::GaveUp { will_retry: reconnect }));
                if matches!(self.radio, Radio::Join { .. }) {
                    // The user is told, and decides.
                    self.end_join(Some(Note::JoinFailed { ssid: self.ssid.clone() }), WifiError::Refused, now);
                } else {
                    self.reconnect_later(reconnect, now);
                }
            }
        }
    }
    fn reconnect_later(&mut self, reconnect: bool, now: i64) {
        self.state = if reconnect { WifiState::Reconnecting } else { WifiState::Disconnected };
        if reconnect {
            self.reconnect_at = Some(now + RECONNECT_DELAY_MS);
        }
    }
    /// The station has an address. False if it came too late, after the join was given up: that connection does not
    /// count.
    pub fn got_ip(&mut self, now: i64) -> bool {
        if self.state == WifiState::Disconnected {
            return false;
        }
        self.retries = 0;
        self.state = WifiState::Connected;
        self.reconnect_at = None;
        if let Radio::Join { id, .. } = self.radio {
            self.joined = Some(id);
            self.actions.push_back(Action::Note(Note::Joined { ssid: self.ssid.clone() }));
            self.done(Operation::Join, id, Ok(()));
            self.free_radio(now);
        }
        true
    }

    /// Runs what is due.
    pub fn tick(&mut self, now: i64) {
        match self.radio {
            Radio::Scan { until, .. } if now >= until => {
                self.actions.push_back(Action::StopScan);
                self.end_scan(Some(WifiError::ScanTimeout), now);
            }
            Radio::Join { until, .. } if now >= until => {
                self.end_join(Some(Note::JoinTimedOut), WifiError::Timeout, now);
            }
            _ => {}
        }
        if let Some((id, until)) = self.stopping
            && now >= until
        {
            self.stopping = None;
            self.done(Operation::Power, id, Err(WifiError::Timeout));
        }
        if let Some(waiting) = &mut self.waiting {
            if now >= waiting.until {
                let id = waiting.id;
                self.waiting = None;
                self.done(Operation::Join, id, Err(WifiError::Timeout));
            } else if now >= waiting.next_stop {
                // Again and again: the scan may only be about to start.
                waiting.next_stop = now + STOP_SCAN_EVERY_MS;
                self.actions.push_back(Action::StopScan);
            }
        }
        if self.reconnect_at.is_some_and(|at| now >= at) {
            self.reconnect_at = None;
            if self.radio != Radio::Free || self.waiting.is_some() {
                self.reconnect_at = self.auto_reconnect.then_some(now + RECONNECT_DELAY_MS);
            } else if self.auto_reconnect && self.state == WifiState::Reconnecting {
                self.state = WifiState::Connecting;
                self.retries = 0;
                self.actions.push_back(Action::Reconnect { ssid: self.ssid.clone() });
            }
        }
    }

    fn free_radio(&mut self, now: i64) {
        self.radio = Radio::Free;
        self.use_radio(now);
    }
    /// Gives the free radio to whoever waits for it.
    fn use_radio(&mut self, now: i64) {
        if self.radio != Radio::Free {
            return;
        }
        if let Some((id, _)) = self.stopping.take() {
            self.forget();
            self.auto_reconnect = false;
            self.state = WifiState::Disconnected;
            self.radio = Radio::Power;
            self.actions.push_back(Action::PowerDown(id));
        } else if let Some(join) = self.waiting.take() {
            self.start_join(join, now);
        }
    }
    fn new_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }
    fn done(&mut self, operation: Operation, id: u32, result: Result<(), WifiError>) {
        self.actions.push_back(Action::Done(operation, id, result));
    }
}

/// The access point does not say that a password is wrong. It stops answering while the two check the key.
fn is_wrong_password(reason: u16) -> bool {
    const HANDSHAKE_TIMEOUT_4WAY: u16 = 15;
    const AUTH_FAIL: u16 = 202;
    const HANDSHAKE_TIMEOUT: u16 = 204;
    matches!(reason, HANDSHAKE_TIMEOUT_4WAY | AUTH_FAIL | HANDSHAKE_TIMEOUT)
}

/// A network name as the user sees it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WifiNetwork {
    pub ssid: String,
    pub rssi: i32,
    pub password_protected: bool,
}
/// One access point from a scan.
#[derive(Clone, Copy)]
pub struct AccessPoint<'a> {
    pub ssid: &'a [u8],
    pub rssi: i8,
    pub open: bool,
}
/// One entry per visible name, in scan order, with the strongest signal of its access points. It counts as
/// protected if any of them is.
pub fn merge_networks<'a>(found: impl Iterator<Item = AccessPoint<'a>>) -> Vec<WifiNetwork> {
    let mut merged: Vec<AccessPoint> = Vec::new();
    for ap in found.filter(|ap| !ap.ssid.is_empty()) {
        match merged.iter_mut().find(|known| known.ssid == ap.ssid) {
            Some(known) => {
                known.open &= ap.open;
                known.rssi = known.rssi.max(ap.rssi);
            }
            None => merged.push(ap),
        }
    }
    let network = |ap: AccessPoint| WifiNetwork {
        ssid: String::from_utf8_lossy(ap.ssid).into_owned(),
        rssi: ap.rssi.into(),
        password_protected: !ap.open,
    };
    merged.into_iter().map(network).collect()
}
