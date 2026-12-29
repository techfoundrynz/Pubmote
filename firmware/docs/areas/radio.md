# Radio: ESP-NOW, Bluetooth, transmitter, receiver, connection, pairing

Nothing here has run on a device. "Same" means: compared with the C code on a computer.

## Where things are

| Code | C++ |
| --- | --- |
| `core/src/{protocol,vesc_utils,telemetry_types}.rs` | the same names in `modules/` |
| `control/src/{transmitter,receiver,connection,commands,pairing,stats}.rs` | `remote/*.c`, `modules/telemetry` |
| `control/src/{comms,espnow,comms_ble}.rs` | `modules/transport/src/*.c` |
| `services/src/{radio_session,vehicle_state}.rs` | `remote/*.c` |
| `hal/src/{esp,host}/espnow.rs`, `hal/src/ble.rs`, `hal/src/{esp,host}/ble_port.rs` | ESP-NOW driver, NimBLE. The Bluetooth host is now `trouble-host` 0.8 |

## Tasks

| Task | Executor | Period |
| --- | --- | --- |
| `transmitter_task`, `receiver_task`, `connection_task` | `Control` (core 0, prio 20) | 20 ms, on a packet, 20 ms. Each has its watchdog entry, as in C |
| `ble_task` | `Bluetooth` (core 0, prio 21) | on an event; RSSI every second |
| `radio_session_task` | `System`; flash writes and driver starts on `Worker` | on a request, queue of 4 |
| `vehicle_monitor_task` | `System` | 100 ms |

All tasks are permanent. Start and stop are signals, and stop waits for the end with the C time limits.

**Why Bluetooth has its own executor.** Control packets must not wait for `System`, where the console, touch and I2C recovery run. NimBLE's
task had priority 21, one above the control tasks, so this is the same order as before: a write wakes `ble_task`, and it goes out before the
transmitter continues. On `Control` it would need a larger stack there, also for remotes that use only ESP-NOW.
A long step of the stack delays stick and transmitter, as it did in C++. How long that is, is not measured.
The executor starts when Bluetooth is first used. Its 8 KB stack is never given back (C++: 4 KB, given back).

**Longest step of each task.** Self-test images and images with `DEBUG_MEMORY` measure it and print `longest poll of <task>: <n> us`.
The transmitter, receiver and connection do not run in the self-test image. Their numbers need a normal image with `DEBUG_MEMORY`.
The limit for `Control` is 500 us. By reading the code, the longest are: both version packets sent in one pass; one received packet with its
listeners or with a channel change; a disconnect.

## Same as the C firmware

- Every packet byte, the order and the tick of each packet, log text, link states, failsafe, reconnect grace, channel search, secret codes and
  pairing. `radio_timeline_test.rs` runs 26 scenarios and compares them with the recorded C code.
- ESP-NOW: station mode, no power save, TX power 52, country JP with channels 1 to 14, unencrypted peers, no long range mode, default rate. The
  calibration of the radio stays in the same NVS place, so both firmwares can use it.
- **No stale stick positions.** NimBLE takes two of its 12 buffers for a write, so at most 6 writes wait, oldest first. A seventh
  fails, and the transmitter pauses 100 ms. Here it is also 6 with the same order, error and pause. An old position never
  waits longer than in C++. `a_stall_delays_at_most_six_writes_in_order` checks this.
- **A link without the write characteristic** stays up, as in C++. Telemetry works, but the board gets no stick (see "Bugs").
- The RSSI read never delays a packet.

## Intentional differences

Bluetooth:

- A scan starts only when the old link has ended. C++ started it while the disconnect was still running.
- Sending starts when the discovery of the board is complete. C++ sent as soon as it had found the write characteristic, some round
  trips earlier. Notifications are switched on after the characteristics are found, not in between.
- Bluetooth can interrupt `Control` after the first part of a packet is queued, as in C++. If the link changes there, the
  parts for the old link are dropped.
- Stop ends as soon as the link is closed, and not after fixed 100 ms. A stop that hangs fails after 5 s and can be repeated.

Channel and tasks:

- `esp_wifi_set_channel` runs on `Control`, so the stick is not read during the call. The channel changes only during pairing, while connecting, and
  after more than 3 s without data. It never does while connected. In C++ the transmitter waited too, because the receiver held the channel lock.
- The transmitter reads the link state once per pass, not several times.
- Received packets are cut to 64 bytes. The longest valid one is shorter.
- A task that hangs cannot be killed. The watchdog resets the remote.
- Tasks and queues are static, so "no memory to start" cannot happen.
- `vehicle_monitor_deinit` is gone. Nothing called it.

## Findings about `trouble-host` 0.8

`hal/src/ble.rs` has a filter between the controller and the stack. It exists because of these:

- **A peer can crash it.** An empty ATT packet, a request that is too short, a list of services with 128-bit UUIDs, or a cut error answer
  reads past the end of the packet. In this firmware a panic is a restart. `ble_filter_test.rs` shows it with the empty packet.
- Impossible handles in an answer overflow a calculation. An empty list makes it ask for ever.
- Answers that nobody asked for fill its queue and block the client.
- It always asks for a larger packet size (MTU). NimBLE here never did, so the filter refuses that request. It answers the MTU request of a board with
  the smaller of both values and not with 256. The size in use is the same.
- Its answer to a request for new connection parameters has the wrong identifier. The filter corrects it.
- It hides the reason of a failed connect and failed updates. The filter reports them.
- After a failed connect it sends one cancel too many. The controller refuses it, without effect.
- It polls without a pause while the controller starts.

Dropped requests get no answer. NimBLE answers "not supported". A board that sends malformed requests waits until its own time limit.

## Bugs in the C++ firmware, ported as they are

- **Control path:** a Bluetooth board without the write characteristic looks connected and shows telemetry, but never gets the stick.
- A Bluetooth link that ends in the first two round trips after the connect is not tried again. It takes the user, or the 30 s limit.
- If the user changes to another board in that moment, the link to the old board is accepted.
- `comms_select_driver` leaves the new driver selected if its start fails.
- A reconnect attempt that cannot start is only logged.
- A connect right after a disconnect waits 2 s.
- The version of a receiver has 16 bits, but the pairing page gets only the lower 8.

## Bugs in the C++ firmware that are fixed here

None in this area.

## To check on a device

- Longest step of each task (see above), with ESP-NOW and Bluetooth.
- Unused stack of `Bluetooth`: the memory report of a normal image with `DEBUG_MEMORY`, after some minutes with a connected
  board. The self-test only scans, so it does not use the stack fully. The longest chain of calls takes 6 of the 8 KB,
  without interrupts and text formatting.
- Range and signal bars next to the C++ firmware.
- Pairing, reconnect and long use with a real Bluetooth board. So far there was only a simulated one.
- Change between ESP-NOW, Bluetooth and Wi-Fi many times, and compare the free internal memory.
- The gaps between packets while settings are saved: see [HARDWARE_TESTS.md](../HARDWARE_TESTS.md).
