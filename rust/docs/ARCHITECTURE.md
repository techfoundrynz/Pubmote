# Architecture of the Rust firmware

For readers who know the C++ firmware. It says what is new, what is the same, and where to find things.

What a rider sees, every byte on the radio, every byte in flash and the whole path from the stick to the
board are the same as in the C++ firmware. What changes is the structure inside: FreeRTOS tasks become async
tasks, and the code is split into layers that only look down.

## Async tasks instead of FreeRTOS tasks

An async task is a function that gives up the processor at each `.await`. It has no stack of its own, so a new
task costs a few hundred bytes and not several kilobytes. The compiler turns it into a state machine. An
*executor* runs many of them on one thread, one after the other. The port uses [Embassy](https://embassy.dev),
the usual async framework for Rust on microcontrollers.

There are four executors. Each is one thread of `esp-rtos`, the small scheduler that Espressif's radio
libraries need in any case.

| Executor | Core, priority | What runs there | C++ tasks |
| --- | --- | --- | --- |
| `Control` | 0, 20 | stick, transmitter, receiver, connection, ESP-NOW | the tasks with priority 20 on core 0 |
| `System` | 0, 5 | touch, button, IMU, haptic, LED, buzzer, power, charger, auto-off, console, Bluetooth host, Wi-Fi and IP | all other small tasks, the button timer, the timer callbacks |
| `Worker` | 0, 2 | work that blocks: saves to flash, switching the radio, core dump commands | `radio-session` |
| `Ui` | 1, 20 | Slint, all screens, the Lua games | `slint_event_loop` |

Long jobs that need a big stack, such as the TLS handshake of an update, get their own thread while they run
(`exec::run_blocking`). Nothing else may make a thread.

Section 1 of [FEATURES.md](FEATURES.md) lists every C++ task and timer with its period, priority, shutdown
order and new home.

### What this means when you write code

| C++ | Rust |
| --- | --- |
| `vTaskDelay(n)` on the control path | `pm_hal::time::delay_ticks(n).await`: it ends at the n-th tick, like FreeRTOS |
| `xTaskDelayUntil` | `pm_hal::time::Periodic` |
| `vTaskDelay(n)` elsewhere | `embassy_time::Timer::after_millis(n).await` |
| a flag that another task polls | a `Signal` or `Watch` that wakes the other task |
| `xQueueSend(..., 0)` | `Channel::try_send`; a full channel is handled like in C |
| `esp_timer`, `xTimer` | a task, or `with_timeout` around the wait |
| interrupt handler + queue | `gpio::wait_for_edge(..).await` |
| `xSemaphoreTake` around shared data | `pm_hal::sync::Mutex`, held for microseconds and never across an `.await` |
| `slint::invoke_from_event_loop` | the same function |

Two limits keep the executors fast. One step of a `Control` task takes at most 500 us, one step of a `System`
task at most 5 ms. So both never wait inside a step: no blocking I2C, no flash write, no busy loop. The C++
control tasks did save the channel and the vehicle type to flash themselves. Now they hand the save to
`Worker`.

A Slint callback cannot wait either. It changes state or sends a command, and the answer comes back through
`invoke_from_event_loop`.

### The control path

The stick controls a vehicle, so this part keeps the values, the order, the periods, the timeouts, the
failsafe, the queue lengths and what happens when a queue is full. The one change is that a C task is now an
async task. Each of these loops names its C function in a comment. Tests run the tasks on a clock that the test
moves by hand, and compare the time and the bytes of each packet with the C code.

`embassy_time::Timer` is not allowed here. It counts microseconds from the call, while FreeRTOS counts whole
ticks. The packets would go out up to 1 ms later than from the C++ firmware.

## Layers

Each layer is a crate, which is Rust's word for a library. A crate may use only crates above it in this table.
Cargo and `tests/tools/check_boundaries.py` check that.

| Crate | Its one job | Where it was in C++ |
| --- | --- | --- |
| `pm-board` | constants of the five boards, read from `platformio.ini` | build flags, `config.h` |
| `pm-core` | logic without hardware and without waiting: packet formats, stick curve, filters, charge estimate, number formats | `modules/`, parts of `remote/` |
| `pm-hal` | the chip: executors, time, pins, buses, radio driver, flash, sleep. One version for the device, one for the computer | ESP-IDF |
| `pm-drivers` | one module per external chip: panels, touch, chargers, IMU, haptic, LED strip | `charge/`, `display/`, `haptic/`, `imu/` |
| `pm-storage` | formats in flash: NVS, LittleFS, partitions, update images, core dumps | ESP-IDF |
| `pm-settings` | settings and pairing: types, defaults, migrations, saving | `remote/settings.c`, `modules/settings` |
| `pm-control` | the control path: stick, transmitter, receiver, connection, pairing, radio links | `remote/`, `modules/transport` |
| `pm-net` | Wi-Fi, IP, TLS, update download | `remote/wifi.c`, `modules/ota` |
| `pm-services` | power, charging, auto-off, LED, buzzer, haptic, IMU, console, diagnostics | `remote/` |
| `pm-lua` | the Lua interpreter | `components/` |
| `pm-ui` | code that Slint makes from the shared `.slint` files | the same, for C++ |
| `pm-screens` | event loop, navigation, screens, games | `ui/`, `screens/` |
| `pm-app` | start order, the list of tasks (`tasks.rs`), connections between the layers | `main.c` |
| `firmware`, `simulator` | the programs | |

The port moves to this layout in two steps. The first step moves the code that depends on nothing else. The
rest stays in `pm-app` under its C++ file names until all parts are there. So you may still find a module in
`crates/app/src/remote` that this table puts elsewhere.

Rules for new code:

1. A lower layer never calls a higher one. A service publishes its state or takes a command, and a screen
   listens. No service touches Slint.
2. Each piece of state has one owner. Others read a copy or send a command.
3. Decide first, then act. A decision is a plain function in `pm-core`: state, input and time go in, the new
   state and the actions come out. That can be tested without hardware. The async task around it stays thin.
4. No memory allocation per packet, per stick reading or per frame.
5. Errors are `Result` values. Bad input never causes a restart.
6. Where a function was split or merged, a comment names the C function.

## Start, stop and watchdog

The start order is the one of `main.c`. Early steps run before the executors do, with blocking calls. Tasks are
started in one file, `crates/app/src/tasks.rs`.

FreeRTOS tasks were created and deleted. An async task usually stays and waits for its start signal. To stop it,
another task sets a stop signal and waits for "stopped". The order of the shutdown steps is the same as in C.

Each task that the C++ firmware put on the watchdog still has its own entry. Each executor has one more, so a
step that never ends restarts the remote.

A log line goes to a buffer, and a `System` task writes it out. A slow USB port can no longer hold up a task.
When the buffer is full, lines are dropped and counted. A crash report is written directly.

## On the computer

`pm-hal` has a second version for the computer. The tests and the simulator run the real application code on it.
Tests use one thread and a clock that moves only when the test says so, so a test of a 30 second timeout takes
no time and always gives the same result. The simulator runs the same async tasks with the real clock.

Neither can show real timing, stack use or radio behaviour. That needs a device.
