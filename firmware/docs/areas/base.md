# Base: chip support, start-up, firmware package

Files: `crates/hal/src/esp/{adc,boot,cache,code_ram,coredump,exec,flash_io,gpio,heap,i2c,log,panic,psram,sleep,sync,system,task,time,timer,wdt}.rs`
and their versions for the computer in `hal/src/host`, `hal/src/psram_timing.rs`, `crates/firmware`, `app/src/{boot,tasks}.rs`, `tools/build.py`,
`tools/build_bootloader.py`, `bootloader/`.

Nothing here has run on a remote. The start-up has run in Espressif's QEMU, see "What QEMU showed".

## How the chip starts

1. The ROM starts the bootloader of ESP-IDF 6.1.1, which picks the app slot from `otadata`. Same as before.
2. `boot::start` sets the clocks. From here until step 5 a watchdog restarts the chip if the start takes more than 9 s, as in ESP-IDF.
3. PSRAM starts, see below. On the four boards with octal PSRAM the program code moves there.
4. The scheduler starts on both cores. Then the RAM that the bootloader used joins the heap.
5. The last core dump is checked and the watchdogs start. The task `main` runs `app::boot::app_main`, which follows the order of `main.c`.
6. `tasks.rs` starts the executors and the permanent tasks.

## PSRAM

`esp-hal` starts PSRAM but leaves out steps that ESP-IDF takes. `psram.rs` adds them:

- **Tuning.** Octal PSRAM at 80 MHz needs a delay that differs between boards and chips. Each start tries ESP-IDF's 14 settings and chooses
  one as ESP-IDF does. The log line "PSRAM 80 MHz, tuned setting .." shows the choice and the settings that work.
- **Memory test**, as `s_test_psram` in ESP-IDF. New: if it fails at 80 MHz, PSRAM runs at 40 MHz, which needs no delay. ESP-IDF restarts again and again.
  If the start hangs in the tuning or the test, the watchdog restarts the chip, and the next start uses 40 MHz.
- **Any maker.** `esp-hal` accepts only chips from AP. ESP-IDF takes every chip that keeps data, for example those from UnilC. The linker gives
  the commands of `esp-hal` to a function in `psram.rs`, which does ESP-IDF's check.
- **No PSRAM.** If there is no working PSRAM, the log says so and the remote restarts after a second, as with ESP-IDF, but without a core dump.

## Code in PSRAM

The C++ firmware uses `CONFIG_SPIRAM_FETCH_INSTRUCTIONS` on all boards but avaspark. It gives most of the frame rate: 55 to 57
FPS instead of 34 to 36. The option `code-in-psram` of esp-hal does not support the ESP32-S3, so `code_ram.rs` does it.

- The code is copied to the end of PSRAM. Then the copy is compared with flash, and the page table points the same addresses at
  it. Pointers, the ELF file and backtraces stay valid.
- **Update images do not change.** The file in flash is an ordinary ESP-IDF image. If PSRAM is too small or the copy is wrong, the code
  stays in flash and the log says so.
- **Constants stay in flash**, as in C++. So a flash write still has to stop both caches, and code that runs at that moment must be
  in internal RAM. Code in PSRAM changes nothing about this rule.
- **Going to deep sleep** changes the CPU clock, and with it the clock of flash and PSRAM. The delay of the tuning is wrong then. So
  `sleep.rs` stops core 1 and slows both down to 20 MHz first, as ESP-IDF does. Nothing else changes the CPU clock after the start: there is
  no light sleep, and a restart resets the memory controller too.
- **Deep sleep** switches PSRAM off. After a wake the bootloader maps the flash again and the copy is made again. The wake check
  for the power button runs before that, in RTC memory. It uses nothing from PSRAM.
- **PSRAM heap** gets smaller by the code size, in steps of 64 KB. About 2.8 MB of code leaves about 5.2 MB of 8 MB.
- **Copy time** is an estimate, not a measurement: 2.8 MB takes about 140 ms at 20 MB/s (DIO flash), and about half with QIO. C++ makes the
  same copy, so the 500 ms hold of the power button should not feel different. Measure it: the log line "Instructions copied
  and mapped to SPIRAM" has the time in front.

## Memory

Board: pingumote. Both at 0.12.1 with Slint 1.20.1; C++ is the image of the release. [baseline.md](baseline.md) has more numbers of an older build.
Repeat the Rust numbers with `python firmware/tools/build.py <board>`.

| Bytes | C++ | Rust | Rust, self-test |
| --- | ---: | ---: | ---: |
| `firmware.bin` | 4,448,704 | 4,557,392 | 3,994,320 |
| Code in flash | 3,264,188 | 3,548,553 | 3,079,613 |
| Constants in flash, with fonts and pictures | 1,008,180 | 900,052 | 807,876 |
| Code in internal RAM | 148,480 | 76,384 | 76,384 |
| Data in internal RAM | 63,784 | 86,936 | 84,840 |
| Fixed internal RAM, sum of the two | 212,264 | 163,320 | 161,224 |
| Internal heap before the first task, at 0.11.7 | not measured | 269,296 | 271,360 |

The larger image still leaves 37 % of the app slot free. All fonts are constants in flash; none is in internal RAM.

QEMU ran the normal image of avaspark, with the changes described below, for 90 s:

| | |
| --- | --- |
| Free internal heap, on the menu, without radio | 103,216 bytes, the same after 5 s and after 89 s |
| Lowest since the start | 97,472 bytes, largest block 96,240 |
| Small blocks in PSRAM | 0 |
| Stack never used | control 5,088, system 5,416, worker 5,684, ui 10,656 bytes |

**Wi-Fi and Bluetooth are missing in these numbers**, and they need the most. So C++ (25 to 33 KB free on the menu, lowest about 1 KB) can only be
compared on a remote, with the memory report of the console.

- Stacks: five executors replace the tasks listed there, the fifth once Bluetooth is used. FreeRTOS has a separate stack for interrupts. esp-rtos
  uses the stack of the running thread, so each thread gets 1 KB more than it asks for. The first start on a Pingumote crashed because two stacks
  were too small, so `tools/stack_check.py` now runs in each build: it adds up the frames of the deepest calls of each task, and stops the
  build if a stack has too little left. The self-test measures the rest, with interrupts and calls through pointers:

  | Thread | Stack | Deepest calls, from the build | Never used, with 1 KB for interrupts |
  | --- | --- | --- | --- |
  | `system` | 12 KB | 8,304 | 7,024 of 13,312 |
  | `worker` | 10 KB | 6,112 | 8,624 of 11,264 |
  | `bluetooth` | 10 KB | 6,448 | 8,256 of 11,264 |
  | `control` | 6 KB | 1,776 | 5,712 of 7,168 |
  | `ui` | 32 KB | 18,144 | 18,960 of 33,792 |
  | `main`, ends after the start | 8 KB | 4,848 | 5,600 of 9,216 |
  | `esp_timer` | 3.5 KB | 528 | 4,640 of 5,120 |
  | `update`, in PSRAM, only during an update | 32 KB | 19,088 | not measured |
  | Idle context of core 0 and 1 | 8 and 4 KB | | 2,356 of 7,544 and 2,960 of 4,096 |

  Measured on a Pingumote with the self-test image. It scans for networks and boards but connects to nothing. The deepest calls of `system` need a
  Wi-Fi connection, those of `worker` a new game. The threads that the radio driver makes for itself are not in the table.
- An `async fn` keeps what it waits for inside its own future, and polling copies it. The I2C driver has a future of 350 bytes, which cost 1.8 KB of
  stack in every layer above it. `i2c::transfer` now keeps it on the heap. That took 7 KB off the start-up and 6 KB off the charger.
- The heap uses TLSF, the algorithm of ESP-IDF. The list that esp-alloc uses by default gets slow with many small blocks.
- Which RAM a block gets follows the ESP-IDF settings: up to 512 bytes internal first, larger blocks PSRAM, 32 KB internal kept
  back for DMA. **New rule**: blocks up to 512 bytes that core 0 asks for may use the reserve. The radio driver, embassy and `Arc` put locks and
  counters there, and the processor's instruction for atomics is not reliable in PSRAM. If such a block has to go to PSRAM after all, it is
  counted. The memory report shows the count, which must be 0. The radio refuses to start in that case.

## Intended differences to the C++ firmware

- **Flash writes stop everything for a moment.** ESP-IDF keeps interrupts in internal RAM running during a flash erase. esp-hal masks all
  interrupts and stops the other core. A sector erase usually takes 20 to 50 ms and can take up to 400 ms. Received radio packets wait in the
  DMA buffers of the radio for that time. A transmit that is due goes out late. Accepted by the lead; see the hardware tests.
- **Interrupt watchdog.** Because of these pauses, one timeout of 300 ms is only a warning. The second in a row causes the panic.
  The hardware resets after 3 s if even the panic code hangs.
- **Brownout.** The hardware resets the chip. ESP-IDF takes an interrupt first, which prints "Brownout detector was triggered". That line is
  gone. The reset reason after the start is still "brownout".
- **Core dump.** It has registers and stacks of all threads, but not the whole RAM (`CAPTURE_DRAM`). The format is unchanged, and
  `firmware_tool` and `esp-coredump` read it. An async task has no stack, so a dump shows the executor and the task that ran.
  `esp-coredump` cannot show thread names, because it looks for a FreeRTOS type. **New**: if several starts in a row crash before "Boot
  complete", only the first one writes a dump. The others would erase the flash every time and lose the cause. This needs the start to get as far as the
  check for an old dump, about 1.1 s.
- **Panics** are Rust panics with file, line and text, and a backtrace in the ESP-IDF format.
- **App description.** The compile time is UTC. The project name, version, ESP-IDF version and ELF hash are where ESP-IDF puts them.
- **ADC.** If the hardware does not answer within 250 ms, the remote restarts. ESP-IDF waits with interrupts off until its
  interrupt watchdog restarts the remote after 300 ms.
- **Log.** A line goes to a buffer and is written by a `System` task. When the buffer is full, lines are dropped and counted.

## Bugs found in the C++ firmware

- **It probably never saves a core dump.** `CONFIG_ESP_COREDUMP_CAPTURE_DRAM=y` adds `.data`, `.bss` and every used heap block. The first two are
  64,684 bytes already, the partition has 65,536 bytes, and stacks and heap come on top. ESP-IDF then prints "Not enough space to
  save core dump!". Read from source and map file, not tried on a device. ESP-IDF's help text asks for 128 KB or more. The Rust dump has about 18 KB
  at start-up.

## Bugs found on the way in the port

- A plain thread that waited for an embassy timer panicked, because the timer accepted only wakers of an embassy executor. The start-up does
  this in the charger code, so no board would have started. QEMU showed it. `exec::block_on` now has its own waker without a lock.
- `esp-hal` does not allow floating point on core 1 before its first interrupt, which saves these registers. A real chip seems to allow it
  after a reset, but no document says so. `boot.rs` now does it in time.
- An executor took at most 8 tasks before it ran for the first time. The start gives it more. The limit is 32 now.
- Embassy wakes tasks while the scheduler's lock is held. A waker must therefore never take `sync::IPC`, or both cores wait for each other.

## What QEMU showed

`tests/tools/boot_qemu.py` runs the packed image of avaspark. Without changes to the firmware it gets through the ROM, the bootloader, PSRAM, both
cores, and writing the settings and reading them after a restart. Then the first battery measurement restarts it, because QEMU has no ADC.

With these local changes the whole firmware starts, and runs for 90 s without a restart: no reading of the ADC, display transfers that end by
themselves, a radio that is not started, no LEDs, and the other level for the button. "Boot complete" appears, and the console answers `help`,
`version` and `settings`. Also seen in QEMU:

- The same with code in PSRAM (quad PSRAM at 80 MHz, without tuning).
- A panic: text, backtrace, the core dump in flash and its check after the restart.
- `shutdown` stops core 1 and slows the memory down. Then it panics with "no wakeup source is enabled", because QEMU does not keep the registers
  for the wake sources. Sleep and wake cannot be tested there.

The script changes the image, because QEMU lacks some registers. Octal PSRAM and its tuning, LEDs, radio, panel and I2C chips cannot run there.

## Uncertain

- A panic text has the path of the source file on the build computer. Cargo's `trim-paths` would remove it, but is unstable.
- The bootloader header allows chip revisions up to 0.99. The one of PlatformIO has no limit.

## To check on a remote

1. Cold start of each board: bootloader messages, "Instructions copied and mapped to SPIRAM", no watchdog reset. This covers octal PSRAM
   and the start of core 1. Note the line "PSRAM 80 MHz, tuned setting .." of each board.
2. Turn the remote off, wait, and turn it on with the button. Then the same with the charger. The way into deep sleep has never run on a chip.
3. Time from the wake to the end of the 500 ms button hold, compared with C++.
4. **Drive for ten minutes while settings are saved again and again** (wheels off the ground). Compare the lost packets with C++. This
   shows what the flash pauses do.
5. The same with an update download that writes flash all the time.
6. Memory report after start, with the menu open, during a game, during an update: free, lowest and largest block. "Small blocks in PSRAM" must be 0.
7. Make it panic (console command). Read the dump with `firmware_tool` and with `esp-coredump`.
8. Stop a task on purpose: the task watchdog must restart the remote after 5 s with the right reset reason.
9. Lower the supply voltage until the brownout reset. The next start must report it.
10. ADC: battery voltage and both stick axes against the C++ firmware on the same remote.
11. Install the Rust firmware as an update over the C++ one, and the C++ one over the Rust one. Settings must survive both.
