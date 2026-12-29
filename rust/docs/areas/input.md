# Input, buzzer, LED, haptic and IMU

## Where things are

| Code | C++ |
| --- | --- |
| `core/src/{stick,button,input_pins}` | the pure part of `remote/remoteinputs.c`, `components/button` |
| `core/src/{buzzer,led}`, `core/src/imu/*` | `remote/{buzzer,led}.c`, `imu/{raise,movement}_detector.c`, `brightness_switch.c`, gestures of `remote/imu.c` |
| `drivers/src/{drv2605,qmi8658,registers}.rs` | the used part of SensorLib 0.5.2, `haptic/drv2605`, `imu/qmi8658` |
| `hal/src/{esp,host}/{pwm,led_strip}.rs`, `hal/src/led_pulses.rs` | LEDC driver, `components/led_strip` over RMT |
| `control/src/{remoteinputs,input_router}.rs`, `services/src/{buzzer,led,haptic,imu}.rs` | the same names |
| `screens/src/screens/{input,imu}_calibration_screen.rs` | the same names |

## Tasks

| Task | Executor | Starts sampling | Period |
| --- | --- | --- | --- |
| `thumbstick_task(activity)` | `Control` | `thumbstick_init`, or new pins | 10 ms from start to start, at least one tick; task watchdog |
| `buttons_task(hooks)` | `System` | `buttons_init` | 5 ms, as the timer of `iot_button` |
| `buzzer_task` | `System` | `buzzer_init` | 50 ms, 10 ms during a sequence |
| `led_task` | `System` | `led_init` | 10 ms |
| `haptic_task` | `System` | `haptic_init` | on a command |
| `imu_task` | `System` | `imu_init` | 50 ms |

- All are permanent and wait for their init function. They may be spawned in any order.
- `input_pins_apply` belongs on `Worker`: it writes flash and then blocks until stick and button have stopped, at most 10 ms.
- The longest synchronous part of the stick task is two ADC readings, two `powf` and the sleep timer reset. Estimated below 150 us, **not measured**.

## Same numbers as the C firmware

- The reference is the C code, built by Espressif's compiler and run in Espressif's QEMU (`tests/tools/input/gen.py`), not a PC build. GCC joins `a * b + c`
  into one instruction with one rounding. The Rust code has `fmaf` in the same places, and a port of picolibc's `powf`.
- An axis is stored only if `new != old`, so `0.0` stays when `-0.0` follows. The sign would reach the board otherwise.
- If a release and the end of the 400 ms hold fall on the same tick, the release wins, as in C.

## Intentional differences

- A task that hangs cannot be killed. C deletes the stick and IMU tasks after 1 s. Here the watchdog resets the remote for the stick task.
- `led_set_brightness` and the other LED functions change the state, and the next frame shows it, at most 10 ms later. C refreshed the strip from the
  calling task, without a lock. The end of the startup effect is checked in the frame loop, not by a timer.
- Haptic: only the latest command counts if several come during one I2C transfer.
- `buzzer_play_sequence` copies the notes, at most 128. C kept a pointer.
- The LED strip uses three RMT memory blocks, so a frame of four LEDs needs no refill interrupt. The signal is the same.
- The IMU page shows the samples of `imu_task` and does not read the sensor itself. In C both read it, so the page could swallow taps.
  A new start of a failed sensor runs in `imu_task`, and the page shows "enabled" as soon as it works.
- The loops of both calibration pages are Slint timers, with the same 30 and 50 ms, not tasks.

## A calibration without a range

`convert_adc_to_axis` divides by the way from the edge of the dead zone to the end of the stick. A calibration can leave no way there: the dead
zone reaches the end (`max <= mid + deadband`, or `min >= mid - deadband`), or minimum, centre and maximum are the same or in the wrong order. C++ then divides
by zero or by a negative number. The result is NaN, full speed, or the wrong direction. NaN also never equals the old value, so the sleep timer
starts again every 10 ms.

Now such a side gives neutral, for every reading. The other side still works. The test compares with the C formula: the same bits for every
reading of the 1,260 recorded calibrations where the side has a range, and for 300,000 random ones.

**The user sees** a stick that does nothing in one direction, and has to calibrate it again.

## Bugs in the C++ firmware, ported as they are

- A failed read of the QMI8658 status gives 0xFF, which looks like a tap.
- A failed DRV2605 calibration still reports success.
- Tones below 77 Hz fail if ACC2 dimming already uses another LEDC clock.
- The list of gesture callbacks can hold a function twice, if an earlier place became free in between.
- `event_to_string` of the IMU page has no text for a double tap ("Unknown").
- The mask of assignable pins omits GPIO 33 to 37 also on boards with quad PSRAM.

## Bugs in the C++ firmware that cannot happen here

- `iot_button_delete` can free a button while its callback runs.
- `led_set_brightness` changes the strip while the LED task writes it.

## To check on a device

- Stick values, noise and the time of the stick task (a pin toggle or the cycle counter around one round).
- One press, double press, hold, and a press that wakes the remote. Boot without delay on a board with a button held down.
- LED colours and order on Pingumote (four LEDs), no flicker while Wi-Fi is on.
- Tone pitch, ACC2 dimming and the GC9A01 backlight at the same time.
- DRV2605 calibration result and all patterns. QMI8658 at both addresses, double tap, raise and lower.
- New input pins from the browser editor while the stick is held.
