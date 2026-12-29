//! Three Wi-Fi networks for the Wi-Fi page. They give an address, but there is no internet behind them, so the
//! update page ends with an error.
#[path = "../../crates/net/tests/common/router.rs"]
mod router;

use embassy_futures::join::join4;
use embassy_time::Timer;
use pm_hal::{
    ApRecord, StationEvent,
    fake::wifi_sta::{self, Call},
};

struct Network {
    name: &'static str,
    /// Empty for an open network.
    password: &'static str,
    rssi: i8,
}
const NETWORKS: [Network; 3] = [
    Network { name: "Workshop", password: "pubmote-1234", rssi: -48 },
    Network { name: "Guest", password: "", rssi: -63 },
    Network { name: "Neighbour", password: "unknown to the user", rssi: -82 },
];
const SCAN_MS: u64 = 1500;
const JOIN_MS: u64 = 300;
/// `WIFI_REASON_4WAY_HANDSHAKE_TIMEOUT`, for a wrong password
const WRONG_PASSWORD: u16 = 15;
const NO_AP_FOUND: u16 = 201;

fn record(network: &Network) -> ApRecord {
    let mut ssid = [0; 33];
    ssid[..network.name.len()].copy_from_slice(network.name.as_bytes());
    ApRecord { ssid, rssi: network.rssi, open: network.password.is_empty() }
}
/// The signal strength, or the reason of a refusal.
fn join(name: &str, password: &str) -> Result<i8, u16> {
    let network = NETWORKS.iter().find(|network| network.name == name).ok_or(NO_AP_FOUND)?;
    if network.password == password { Ok(network.rssi) } else { Err(WRONG_PASSWORD) }
}

/// Starts a thread that answers the station.
pub fn start() {
    wifi_sta::with(|s| s.records = NETWORKS.iter().map(record).collect());
    let run = || {
        let (stack, mut runner) = router::network();
        let seen = Default::default();
        pm_hal::exec::block_on(join4(
            runner.run(),
            router::dhcp(stack, Clone::clone(&seen)),
            router::dns(stack, seen),
            answer_the_station(),
        ));
    };
    // The buffers of the services are on its stack.
    let thread = std::thread::Builder::new().name("access point".into()).stack_size(4 << 20);
    thread.spawn(run).expect("no thread for the access point");
}
async fn answer_the_station() {
    let (mut name, mut password) = Default::default();
    loop {
        Timer::after_millis(10).await;
        for call in wifi_sta::with(|s| std::mem::take(&mut s.calls)) {
            match call {
                Call::ScanStart => {
                    Timer::after_millis(SCAN_MS).await;
                    wifi_sta::emit(StationEvent::ScanDone);
                }
                Call::SetConfig(new_name, new_password) => (name, password) = (new_name, new_password),
                Call::Connect => {
                    Timer::after_millis(JOIN_MS).await;
                    match join(&name, &password) {
                        Ok(rssi) => {
                            wifi_sta::with(|s| s.rssi = Some(rssi));
                            wifi_sta::set_link(true);
                        }
                        Err(reason) => wifi_sta::emit(StationEvent::Disconnected { reason }),
                    }
                }
                Call::Disconnect => {
                    wifi_sta::with(|s| s.rssi = None);
                    wifi_sta::set_link(false);
                }
                Call::ScanStop | Call::ScanRecords(_) | Call::ClearApList => {}
            }
        }
    }
}
