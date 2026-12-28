# Wi-Fi station, updates and their screens

Files: `core/src/{wifi,update}.rs` (decisions), `net/src/wifi.rs` (station), `net/src/ip.rs` (DHCP, DNS, TCP), `net/src/tls`,
`net/src/http.rs`, `net/src/update.rs` (update client), `screens/src/screens/{update,wifi}_screen.rs`.

## How it works

- `core::wifi::Wifi` holds the state of the station and decides. `wifi_task` runs its actions. Dropping the future of
  `wifi_connect_to_network` cancels the join, so there is no cancel callback.
- The IP stack is embassy-net, on the `System` executor, in two tasks. `net_driver_task` moves the packets, `net_task` serves the
  connection. They must stay apart: every use of a socket wakes the task that moves the packets. In one task a waiting read woke itself
  for ever, and `Worker`, which writes the flash, would have had no CPU time.
- TLS runs on a thread of its own on core 0 with a stack of 32 KB in PSRAM. `TcpStream` sends its work to `net_task`. Each flash write goes to
  `Worker`, because that needs a stack in internal RAM.
- TLS is rustls without changes, with a crypto provider made from the RustCrypto crates. rustls counts references with atomics, which do not
  work in PSRAM. Blocks up to 512 bytes made on core 0 are in internal RAM; all blocks with counters are smaller, and that is checked when
  compiling.
- The certificate chain and the host name are always checked. The dates are not, because the remote has no clock. The C++ firmware
  does not check them either.

## Differences to the C++ firmware

Station:

- An address that arrives after the join was given up is ignored. See "Bugs" below.
- A scan whose end is never reported fails after 20 s with `ESP_ERR_WIFI_TIMEOUT`. C++ waited for ever.
- `wifi_disconnect` always ends in the state "disconnected", also if the driver reports an error.
- Cancel works at once, not within 200 ms.
- The log of a scan shows the merged entries. Lines about NVS, netif and the event loop are gone, as these parts do not exist.
- Names that are not UTF-8 are shown with replacement characters. Such a network cannot be joined from the list.
- Passwords are not overwritten in memory after use.

Updates:

- A redirect from HTTPS to HTTP gives `ESP_ERR_HTTP_REDIRECT_DOWNGRADE`. An API address with `http://` is not supported.
- The trusted issuers are those of Mozilla in the crate `webpki-roots`, not the bundle of ESP-IDF. Updating the crate updates them.
- A wildcard for a whole top-level domain, and a certificate that has its name only in the common name, are refused.
- ESP-IDF limits a request line to 1024 bytes. That limit is gone.
- A release list nested deeper than 16 levels is refused.
- The image is checked once, before the boot selection. ESP-IDF checked it twice.
- The line with the smallest free stack has the tag `PUBMOTE-OTA`.

Screens:

- The update page reacts at once, not within 100 ms. The RSSI log still comes once a second.
- An update cannot start without a selected release. C++ would have used an empty entry.

## Bugs in the C++ firmware

- A late address revives a cancelled join: the state becomes "connected", and auto-reconnect then keeps a network that the user left.
  Fixed here.
- `UpdateInfo.download_url` has 256 bytes, but release addresses up to 511 are accepted. A longer one is cut without a message, and the
  download fails. Fixed here. Today's addresses are shorter.

## Gaps and open questions

- **WPA3.** The C++ firmware can join a network that allows only WPA3. The documentation of esp-radio says that it does not support this. The settings
  passed to the driver are the same as in C++ (WPA2 as the minimum, protected management frames possible).
- An access point that ends the connection right after DHCP, roaming, and networks with several access points were only simulated.
- `installs_the_newest_release` writes a released C++ image with the Rust client into the simulated flash and selects it. The other direction, the C++
  updater with a Rust image, was not run. The image format itself is checked by the store and tools areas.

## To check on a remote

- Nothing of this has run on a device.
- Join, scan and reconnect with WPA2, open and WPA3 networks.
- One update from a C++ firmware to Rust, and one back.
- Time of the TLS handshake and the download, and whether the UI stays smooth meanwhile.
- Free internal RAM while Wi-Fi and TLS run, `heap::small_blocks_in_psram()` (must stay 0), and the smallest free stack from the log line
  "Updater stack minimum free".
- Leave the page during the join, during the download and during the check.
- Radio back to the board after a scan, a join and a failed start.
