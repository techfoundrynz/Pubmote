# Wi-Fi station, updates and their screens

Files: `core/src/{wifi,update}.rs` (decisions), `net/src/wifi.rs` (station), `net/src/ip.rs` (DHCP, DNS, TCP), `net/src/tls`,
`net/src/http.rs`, `net/src/update.rs` (update client), `screens/src/screens/{update,wifi}_screen.rs`.

## How it works

- `core::wifi::Wifi` holds the state of the station and decides. `wifi_task` runs its actions. Dropping the future of
  `wifi_connect_to_network` cancels the join, so there is no cancel callback.
- The IP stack is embassy-net, on the `System` executor, in two tasks. `net_driver_task` moves the packets, `net_task` serves the
  connection. They must stay apart: every use of a socket wakes the task that moves the packets. In one task a waiting read woke itself
  for ever, and `Worker`, which writes the flash, would have had no CPU time.
- TLS runs on a thread of its own on core 0 with a stack of 32 KB in PSRAM and priority 1, below `Worker`. `TcpStream` sends its work to
  `net_task`. Each flash access goes to `Worker`, because that needs a stack in internal RAM.
- The image check reads 4 KB per job, so other saves run in between. It hashes on the TLS thread.
- TLS is rustls without changes, with a crypto provider made from the RustCrypto crates. rustls counts references with atomics, which do not
  work in PSRAM. Blocks up to 512 bytes made on core 0 are in internal RAM; all blocks with counters are smaller, and that is checked when
  compiling.
- The certificate chain and the host name are always checked. The dates are not, because the remote has no clock. The C++ firmware
  does not check them either.

- A server may send eight intermediate certificates at most.

## Start and stop of the driver

`hal/src/esp/wifi_core.rs` does what `esp_wifi_init` and `esp_wifi_deinit` of ESP-IDF do, and esp-radio does not:

- **A start that fails half-way is undone** while the radio still has power: stop, supplicant, driver, as in `wifi_deinit_internal`. esp-radio
  only switched the power off. The next start then took the half-started driver for a good one.
- **A stop that fails is not forgotten.** `is_init` stays true and the next call tries again.

esp-radio is unchanged. The linker option `--wrap` in `firmware/build.rs` sends its calls of ten driver functions through that file. The linked
image was checked: each of these calls goes there. To force the errors on a remote, let one of the `__wrap_` functions return
`ESP_ERR_NO_MEM`.

esp-radio also keeps received frames in a queue that is only emptied while the station is joined. The frames now go to a queue of our own
(`wifi_sta.rs`), which is emptied before the driver frees their memory.

`esp_wifi_stop` waits up to 5 s for its last frames (500 rounds of 10 ms in the library). The watchdog of `Worker` is off during this call;
the one of the idle context is on, as in C++.

## Time and the watchdog

The watchdog restarts the remote if `Worker` or the idle context of core 0 gets no turn for 5 s. The TLS thread is below `Worker`, and gives the
idle context 1 ms before each long step. So the longest single step counts, not the sum.

The steps were counted in QEMU, with the code and compiler settings of the firmware. QEMU counts instructions, not the waits for memory. The time
is for 240 MHz and two cycles per instruction, which is an estimate.

| Step | Million instructions | Estimate |
| --- | --- | --- |
| Check a P-384 signature | 98 | 0.8 s |
| Check a P-256 signature | 16 | 0.13 s |
| Check an RSA signature, 4096 / 2048 bits | 15 / 4 | 0.13 / 0.03 s |
| Key exchange P-384, each half | 95 | 0.8 s |
| Key exchange P-256, start / end | 27 / 15 | 0.23 / 0.12 s |
| Key exchange X25519, each half | 4 | 0.03 s |
| Decrypt 16 KB, ChaCha20 / AES-256 | 1.4 / 6.3 | 0.01 / 0.05 s |
| SHA-256 of 16 KB; of an image of 4.3 MB | 1.2; 310 | 0.01 s; 2.6 s |

- The longest step stays below 5 s even if it takes five times the estimate (4.1 s). A handshake with two P-384 checks is about 2 s.
- A chain is checked once. The date that fits is searched before that without the signatures. A bad server cannot make it repeat them.
- The image check sleeps 1 ms after every 64 KB.
- The erase of the slot was never one job: each write of 4 KB erases two sectors at most (45 to 400 ms each), as in C++.
- The other jobs of this area on `Worker` are the start of the driver, reads of the settings, and the boot selection. All are short.

## Differences to the C++ firmware

Station:

- The driver does not keep its settings in NVS (`CONFIG_ESP_WIFI_NVS_ENABLED` in C++). The firmware sets the mode, country and network at each start
  anyway, and has the network in its own settings. What an old firmware left in the NVS namespace of the driver stays there unused.
- Send buffers are allocated for each frame, 16 at most. C++ has 8 fixed ones. esp-radio has no setting for that. The driver needs less memory
  when idle, and a frame can fail if the internal RAM is full. TCP then sends it again.
- An address that arrives after the join was given up is ignored. See "Bugs" below.
- A scan whose end is never reported fails after 20 s with `ESP_ERR_WIFI_TIMEOUT`. C++ waited for ever.
- `wifi_disconnect` always ends in the state "disconnected", also if the driver reports an error.
- Cancel works at once, not within 200 ms.
- The log of a scan shows the merged entries. Lines about NVS, netif and the event loop are gone, as these parts do not exist.
- Names that are not UTF-8 are shown with replacement characters. Such a network cannot be joined from the list.
- Passwords are not overwritten in memory after use.

Updates:

- A redirect from HTTPS to HTTP gives `ESP_ERR_HTTP_REDIRECT_DOWNGRADE`. An API address with `http://` is not supported.
- TLS 1.3 is offered too, and preferred. C++ has TLS 1.2 only.
- Key exchange is always ECDHE, encryption AES-GCM or ChaCha20-Poly1305. The old suites with a static RSA key or with CBC, which mbedTLS still offers,
  are gone. Servers that know nothing newer cannot be used; GitHub and the release server do.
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

- **WPA3 and OWE.** The C++ firmware can join networks that allow only WPA3 (SAE), and "Enhanced Open" ones (OWE). This one cannot, and
  no option of esp-radio changes that:
  - The hand-shakes are in `libwpa_supplicant.a` of the crate `esp-wifi-sys-esp32s3` 0.4.0. It was built without `CONFIG_WPA3_SAE` and
    `CONFIG_OWE_STA`: its files `sae.c.obj` and `esp_wpa3.c.obj` contain no code, and `esp_owe.c.obj` has 4 bytes.
  - The closed driver has hooks for SAE messages, but filling them in from Rust is not enough. The parts of the supplicant that announce these key types
    and handle their keys were left out of the same library.
  - Mixed networks (WPA2 and WPA3) still work: without the hooks the driver chooses WPA2. This was read in the disassembly, not tried.
  - The way out is a `libwpa_supplicant.a` built from ESP-IDF 6.1.1 with both options, together with its elliptic curve code. This adds C code
    and must fit the driver version of the crate. A request to esp-rs for libraries with SAE is the other way.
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
