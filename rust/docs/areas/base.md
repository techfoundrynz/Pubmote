# Base: chip support, start-up, firmware package

Files: `crates/hal/src/esp/{adc,boot,code_ram,coredump,exec,flash_io,gpio,heap,i2c,log,panic,sync,system,task,time,timer,wdt}.rs`
and their versions for the computer in `hal/src/host`, `crates/firmware`, `app/src/{boot,tasks}.rs`, `tools/build.py`,
`tools/build_bootloader.py`, `bootloader/`.

Nothing here has run on a remote. The start-up has run in Espressif's QEMU, see "What QEMU showed".

## How the chip starts

1. The ROM starts the bootloader of ESP-IDF 6.1.1, which picks the app slot from `otadata`. Same as before.
2. `boot::start` sets the clocks and adds PSRAM. On the four boards with octal PSRAM it copies the program code there.
3. The scheduler starts on both cores. Then the RAM that the bootloader used joins the heap.
4. The last core dump is checked. The task `main` runs `app::boot::app_main`, which follows the order of `main.c`.
5. `tasks.rs` starts the executors and the permanent tasks.

## Code in PSRAM

The C++ firmware uses `CONFIG_SPIRAM_FETCH_INSTRUCTIONS` on all boards but avaspark. It gives most of the frame rate: 55 to 57
FPS instead of 34 to 36. The option `code-in-psram` of esp-hal does not support the ESP32-S3, so `code_ram.rs` does it.

- The code is copied to the end of PSRAM. Then the page table points the same addresses at the copy. Pointers, the ELF file and backtraces
  stay valid.
- **Update images do not change.** The file in flash is an ordinary ESP-IDF image. If PSRAM is too small, the code stays in flash
  and the log says so.
- **Constants stay in flash**, as in C++. So a flash write still has to stop both caches, and code that runs at that moment must be
  in internal RAM. Code in PSRAM changes nothing about this rule.
- **Deep sleep** switches PSRAM off. After a wake the bootloader maps the flash again and the copy is made again. The wake check
  for the power button runs before that, in RTC memory. It uses nothing from PSRAM.
- **PSRAM heap** gets smaller by the code size, in steps of 64 KB. About 2.8 MB of code leaves about 5.2 MB of 8 MB.
- **Copy time** is an estimate, not a measurement: 2.8 MB takes about 140 ms at 20 MB/s (DIO flash), and about half with QIO. C++ makes the
  same copy, so the 500 ms hold of the power button should not feel different. Measure it: the log line "Instructions copied
  and mapped to SPIRAM" has the time in front.

## Memory

C++ numbers are from [baseline.md](baseline.md). The Rust numbers come from a build where the unfinished functions of other areas were
empty. **Repeat them when everything is in**, with `python rust/tools/build.py <board>`. Board: pingumote.

| | C++ | Rust, not complete |
| --- | ---: | ---: |
| Code in flash | 3,211,136 | 2,845,965 |
| Constants in flash | 990,492 | 782,096 |
| Internal heap at start | not measured | 282,256 |

The two firmwares cannot be compared by the heap at start alone: C++ counts free heap while the menu is open (25 to 33 KB, lowest
about 1 KB). Compare the same moments on a device with the memory report of the console.

- Stacks: four executors with 6, 8, 8 and 32 KB, and a fifth with 8 KB once Bluetooth is used, replace the tasks listed there. FreeRTOS has a separate stack for interrupts. esp-rtos uses
  the stack of the running thread, so each thread gets 1 KB more than it asks for.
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
  `esp-coredump` cannot show thread names, because it looks for a FreeRTOS type.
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
- Embassy wakes tasks while the scheduler's lock is held. A waker must therefore never take `sync::IPC`, or both cores wait for each other.

## What QEMU showed

`tests/tools/boot_qemu.py` runs the packed image of avaspark. It gets through: ROM, bootloader, PSRAM, both cores, writing settings and
reading them after a restart, button, ADC calibration, the error path of a missing charger, power management, first steps of the display.
It then stops at a function that is not finished yet. The panic text, the core dump in flash and its check after the restart work as well. The
same image with code in PSRAM behaves the same.

The script changes the image, because QEMU lacks some registers. Octal PSRAM, LEDs, radio, panel and I2C chips cannot run there.

## Uncertain

- The bit that allows floating point (`CPENABLE`) is undefined after a reset. Core 0 sets it first. Core 1 saves floating point registers in
  its first interrupt, before any of our code runs. QEMU starts with 0 and fails there. The chip seems to start with 1, because esp-hal
  works on it, but no document says so.
- A panic text has the path of the source file on the build computer. Cargo's `trim-paths` would remove it, but is unstable.
- The bootloader header allows chip revisions up to 0.99. The one of PlatformIO has no limit.

## To check on a remote

1. Cold start of each board: bootloader messages, "Instructions copied and mapped to SPIRAM", no watchdog reset. This covers octal PSRAM
   and the start of core 1.
2. Time from the wake to the end of the 500 ms button hold, compared with C++.
3. **Drive for ten minutes while settings are saved again and again** (wheels off the ground). Compare the lost packets with C++. This
   shows what the flash pauses do.
4. The same with an update download that writes flash all the time.
5. Memory report after start, with the menu open, during a game, during an update: free, lowest and largest block. "Small blocks in PSRAM" must be 0.
6. Make it panic (console command). Read the dump with `firmware_tool` and with `esp-coredump`.
7. Stop a task on purpose: the task watchdog must restart the remote after 5 s with the right reset reason.
8. Lower the supply voltage until the brownout reset. The next start must report it.
9. ADC: battery voltage and both stick axes against the C++ firmware on the same remote.
10. Install the Rust firmware as an update over the C++ one, and the C++ one over the Rust one. Settings must survive both.
