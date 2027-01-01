# Dimming and HBM

Both settings are under **Menu > Display**, and you can use them together.

**Dimming** saves power on the Stats page while the remote is lowered: to half of your brightness, or to a dark screen.
It needs a motion sensor.

**HBM mode** uses the high brightness mode of AMOLED panels, which is brighter than 100%. The panel must have it.

| HBM mode | Stats page, remote raised | Stats page, remote lowered | Other pages |
| --- | --- | --- | --- |
| Off | your brightness | your brightness | your brightness |
| Raise | HBM | your brightness | your brightness |
| Always | HBM | HBM, unless **Dimming** is on | HBM |

- The Display page only shows what the remote can do. **Raise** also needs a motion sensor.
- Your brightness setting never changes. If you move its slider, **Always** goes off.
- During a dialog, a long operation and in pocket mode, nothing is dimmed, and only **Always** gives HBM.
- The stats page starts as "lowered", until the sensor says something else.
- Raising the remote also starts the auto-off time again, if the brightness depends on it.
- The [charge page](charging.md#charge-page) goes dark by itself after 30 seconds, whatever you chose.

## How it knows

The motion sensor is read about 20 times per second. Only the acceleration counts, not the rotation.

- **Raised**: the display points up enough to read it (Z above 0.75 of gravity), and the remote was moved or lowered
  in the last 2.5 seconds. So a remote that lies on a table at the start does not count as raised.
- **Lowered**: Z is below 0.55. Between the two values nothing changes, so it does not flicker.
- **After 15 seconds** it counts as lowered again. A hand that holds still and a table look the same to the sensor.
  Moving or lowering the remote starts it again.
- **A change applies at once.** For the next 500 ms, the display ignores a change back. After that, the position at
  that moment counts.

| Value | In `raise_detector.rs` | |
| --- | --- | --- |
| Raised, lowered | `ENTER_Z`, `EXIT_Z` | 0.75, 0.55 |
| Movement that counts | `PICKUP_RESIDUAL_G` | 0.12 g away from the filtered position |
| Filter for the position | `FILTER_MS` | 150 ms |
| Time from movement to raised | `ARM_MS` | 2.5 s |
| Longest time raised | `MAX_RAISED_MS` | 15 s |
| Valid strength of the acceleration | `MIN_ACCEL_G`, `MAX_ACCEL_G` | 0.8 to 1.2 g |
| Bad readings until it counts as lowered | `INVALID_MS` | 500 ms |
| Gap after which the filter starts again | `SAMPLE_GAP_MS` | 250 ms |

The 500 ms for a change back are in `brightness_switch.rs`. **These values have not been tuned with recordings of
real rides.**

## In the code

| Part | File in `firmware/crates` |
| --- | --- |
| Raised or lowered, change back | `core/src/imu/raise_detector.rs`, `core/src/imu/brightness_switch.rs` |
| Movement, for the charge page | `core/src/imu/movement_detector.rs` |
| Which setting gives which brightness | `settings/src/dimming.rs` |
| Reading the sensor | `services/src/imu.rs` |
| Stats page | `screens/src/screens/stats_screen.rs` |

Tests, in `firmware`:

```sh
cargo test -p pm-core --test imu_test
cargo test -p pm-screens --test pose_brightness_test
```

## Tuning with recordings

1. Set `DEBUG_IMU` in `services/src/imu.rs` to `true`, build and flash. Do not commit that.
2. Save the log to a file. Each reading gives a line: time in ms, acceleration X, Y, Z in g, rotation X, Y, Z in
   degrees per second, two flags for valid values, and whether the remote counts as raised.

   ```text
   raise_trace,12345,0.0120,-0.0310,0.9980,0.100,0.200,-0.100,1,1,0
   ```

3. Record each of these on its own: raising and lowering with both hands, picking up without turning, reading for
   more than 3 seconds, lying on a table, face down, in a pocket, and riding with vibration and turns.
4. Change the constants and run the recording again:

   ```sh
   cd firmware
   cargo run -p pm-core --example raise_trace_replay -- monitor.log > replay.csv
   ```

   The last two columns are the state from the recording and the new one. Split the log at each restart, because the
   time must only go up.
