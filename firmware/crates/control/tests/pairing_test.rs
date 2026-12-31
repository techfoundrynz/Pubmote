//! The pairing steps.
use pm_control::{
    commands::process_board_data,
    comms::{self, *},
    connection::{self, *},
    events::{ControlEvents, PairingEvent, control_set_listener},
    pairing::*,
    receiver,
};
use pm_core::protocol::command::REM_PAIR_BOND;
use pm_hal::{EspErr, EspResult, fake, sync::Critical};
use pm_settings::{
    state::{SettingsSnapshot, settings_get_pairing, settings_state_init},
    types::Mac,
};
use std::sync::Mutex;

const PEER: Mac = [1, 2, 3, 4, 5, 6];
const SECRET: [u8; 4] = [0x81, 0x23, 0x45, 0x67];

#[derive(Clone, PartialEq, Debug)]
enum Call {
    SetChannel(u8),
    Connect(Mac, u8),
    Disconnect(Mac),
    Send(Mac, Vec<u8>),
}
static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());
static EVENTS: Mutex<Vec<PairingEvent>> = Mutex::new(Vec::new());
static SEND_ERROR: Critical<Option<EspErr>> = Critical::new(None);
fn take<T>(list: &Mutex<Vec<T>>) -> Vec<T> {
    core::mem::take(&mut *list.lock().unwrap())
}

struct Recorder;
impl Recorder {
    /// Everything that touches the peer or the channel must hold the lock.
    fn locked(&self, call: Call) -> EspResult {
        assert!(receiver::fake::channel_is_locked(), "{call:?}");
        CALLS.lock().unwrap().push(call);
        Ok(())
    }
}
impl CommsDriver for Recorder {
    fn is_initialized(&self) -> bool {
        true
    }
    fn register_recv_cb(&self, _: Option<RecvCb>) -> EspResult {
        Ok(())
    }
    fn register_send_cb(&self, _: Option<SendCb>) -> EspResult {
        Ok(())
    }
    fn register_discovery_cb(&self, _: Option<DiscoveryCb>) -> EspResult {
        Ok(())
    }
    fn send(&self, peer: &Mac, data: &[u8]) -> EspResult {
        self.locked(Call::Send(*peer, data.to_vec()))?;
        SEND_ERROR.get().map_or(Ok(()), Err)
    }
    fn connect_peer(&self, peer: &Mac, channel: u8) -> EspResult {
        self.locked(Call::Connect(*peer, channel))
    }
    fn disconnect_peer(&self, peer: &Mac) -> EspResult {
        CALLS.lock().unwrap().push(Call::Disconnect(*peer));
        Ok(())
    }
    fn peer_exists(&self, _: &Mac) -> bool {
        true
    }
    fn get_peer_channel(&self, _: &Mac) -> u8 {
        0
    }
    fn set_channel(&self, channel: u8) -> EspResult {
        self.locked(Call::SetChannel(channel))
    }
}
fn event(data: &[u8]) -> CommsEvent {
    CommsEvent::new(&PEER, data, 6, -50)
}
fn saves() -> usize {
    fake::log::lines().iter().filter(|l| l.contains("Saving pairing data...")).count()
}
fn state() -> PairingState {
    connection_get_pairing_state()
}

#[test]
fn pairing_steps() {
    let _g = fake::start();
    connection::fake::reset();
    receiver::fake::reset();
    comms::fake::reset();
    comms::fake::set_driver(Some(&Recorder));
    control_set_listener(ControlEvents {
        activity: || (),
        pairing: |event| EVENTS.lock().unwrap().push(event),
        connection: || (),
        inputs_changed: || (),
    });
    let mut initial = SettingsSnapshot::ZERO;
    initial.pairing.default_index = -1;
    settings_state_init(&initial);

    // The packet carries the address of the sender and the channel.
    let mut init = [1, 2, 3, 4, 5, 6, 11];
    let start = |init: &[u8]| pairing_process_init_event(init, &event(init));
    assert!(!start(&init[..6]));
    init[0] = 9;
    assert!(!start(&init));
    init[0] = 1;
    fake::sync::deny_timed_locks(true);
    assert!(!start(&init));
    fake::sync::deny_timed_locks(false);
    assert_eq!(take(&CALLS), []);
    SEND_ERROR.set(Some(EspErr::FAIL));
    assert!(!start(&init));
    assert_eq!(state(), PairingState::Unpaired);
    assert!(!receiver::fake::channel_is_locked());
    take(&CALLS);
    SEND_ERROR.set(None);
    assert!(start(&init));
    assert_eq!(state(), PairingState::Pairing);
    assert!(!receiver::fake::channel_is_locked());
    let answer = Call::Send(PEER, vec![REM_PAIR_BOND, 0]);
    assert_eq!(take(&CALLS), [Call::SetChannel(11), Call::Connect(PEER, 11), answer.clone()]);
    assert_eq!(settings_get_pairing().remote_addr, PEER);

    assert!(!pairing_process_bond_event(&SECRET[..3]));
    assert_eq!(take(&EVENTS), []);
    assert!(pairing_process_bond_event(&SECRET));
    assert_eq!(state(), PairingState::Pending);
    assert_eq!(take(&EVENTS), [PairingEvent::SecretReceived(0x8123_4567)]);
    assert!(!pairing_process_bond_event(&SECRET));
    assert_eq!(take(&EVENTS), []);

    assert!(!pairing_process_completion_event(&[1, 0]));
    assert_eq!(saves(), 0);
    assert!(pairing_process_completion_event(&[1]));
    assert_eq!((state(), saves()), (PairingState::Paired, 1));
    assert_eq!(take(&EVENTS), [PairingEvent::Completed]);
    // Connects to the new board, which is the default one now.
    assert_eq!(take(&CALLS), [Call::SetChannel(11), Call::Connect(PEER, 11)]);
    assert_eq!(connection_get_state(), ConnectionState::Connecting);
    let saved = settings_get_pairing();
    assert_eq!((saved.device_count, saved.default_index, saved.devices[0].secret_code), (1, 0, 0x8123_4567));
    assert!(!pairing_process_completion_event(&[1]));
    assert_eq!(saves(), 1);

    // Bluetooth: the address in the packet does not count, and the channel is the address type.
    fake::exec::block_on(comms_select_driver(CommsType::Ble)).unwrap();
    init[0] = 9;
    assert!(start(&init));
    assert_eq!(take(&CALLS), [Call::Connect(PEER, 0x86), answer]);
    assert_eq!(settings_get_pairing().channel, 0x86);
    assert!(pairing_process_bond_event(&SECRET));
    assert!(!pairing_process_completion_event(&[0]));
    assert_eq!((state(), saves()), (PairingState::Unpaired, 1));
    assert_eq!(take(&EVENTS), [PairingEvent::SecretReceived(0x8123_4567)]);

    assert!(connection_get_auto_reconnect());
    handle_receiver_api_version_too_low(1);
    assert!(!connection_get_auto_reconnect());
    assert_eq!(connection_get_state(), ConnectionState::Disconnected);
    assert_eq!(take(&CALLS), [Call::Disconnect(PEER)]);
    let minimum = pm_board::MIN_RCV_API_VERSION as u8;
    assert_eq!(take(&EVENTS), [PairingEvent::IncompatibleReceiver { version: 1, minimum }]);

    // A board with version 1 sends shorter telemetry. The first packet ends the connection attempt.
    connection_set_auto_reconnect(true);
    connection_update_state(ConnectionState::Connecting);
    let mut telemetry = [0; 32];
    assert!(!process_board_data(&telemetry), "wrong code");
    assert_eq!((connection_get_state(), take(&EVENTS)), (ConnectionState::Connecting, vec![]));
    telemetry[..4].copy_from_slice(&SECRET);
    for _ in 0..2 {
        assert!(!process_board_data(&telemetry));
        assert_eq!(connection_get_state(), ConnectionState::Disconnected);
        assert!(!connection_get_auto_reconnect());
    }
    assert_eq!(take(&CALLS), [Call::Disconnect(PEER)]);
    assert_eq!(take(&EVENTS), [PairingEvent::IncompatibleReceiver { version: 1, minimum }]);
}
