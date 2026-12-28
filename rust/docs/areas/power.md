# Power, charging and deep sleep

Files: `services/src/{powermanagement,wake_button_sampler,sleep_timer}.rs`, `services/src/charge/*`,
`screens/src/screens/charge_screen.rs`, `core/src/{battery,charge_estimator,charge_screen_state,wake}.rs`,
`drivers/src/{sy6970,axp2101,charger_registers}.rs`, `hal/src/{ulp_fsm,wake_sampler}.rs` and `sleep`, `ulp` in `hal/src/{esp,host}`.

## How it works now

- Power management and the sleep timer are tasks on the `System` executor. The early wake check runs before the executors, with
  `exec::block_on`.
- Each charger driver has one owner, an async mutex in `charge_driver.rs`. The UI only reads a copy of the diagnostics.
- `wake.rs` decides why the remote woke and what a change of USB power means. `powermanagement.rs` acts on it.
- The ULP program is 15 constant words, made by small `const fn` encoders (`ulp_fsm.rs`). They are equal to the words that the macros of
  ESP-IDF make, for all pads and both levels (`wake_ulp_program.txt`).
- The wake stub is Rust code in RTC fast memory. No assembly was needed. The linked program was checked: code and constants are in
  that memory, and the only call goes to the ROM (`ets_delay_us`).
- The ULP needs its program at address 0x50000000. `ulp::arm` checks this and returns an error otherwise.

## Differences to the C++ firmware

- A request to shut down or for shipping mode is handled at once. The C task looked every 100 ms.
- The sleep timer is a deadline. An input that moves it back does not wake the task, which finds the new deadline at the end of the old one.
  The remote turns off at the same time as before.
- Before sleep the power task waits up to 2 s for pending saves, then logs "Saves did not finish before sleep" and goes on. In C, saves ran on
  the calling task. The watchdog limit is 5 s.
- Power management shares its executor with other tasks. If one of them hangs, the power task cannot run, and the task watchdog restarts the remote
  after 5 s. In C the power task still ran then, and a 10 s hold turned the remote off. A hanging UI does not matter, it has another executor.
- A 20 ms or 100 ms time limit of a charger read ends the wait in the driver, so `i2c.c`'s "I2C read failed" line is missing then. The result
  is the same. Transfers that fail at once are logged as before.
- `RTC_NOINIT` data is zero after power-on. In C it is random and compared with a marker. The marker is still checked.
- Going to sleep: `esp-hal` does not stop the other core first. ESP-IDF does. The chip cuts the power of both cores.
- A watchdog resets the chip if it does not get into deep sleep within 1 s, as in ESP-IDF. `esp-hal` has none.
- The regulator, the memory and the debug attenuation settings are those of ESP-IDF. `esp-hal`'s own default uses less power, but RTC pads then do not
  work as inputs.
- `libm::fmaf` replaces the fused multiply-add of the C compiler in the estimator. Random charge curves give the same bits.

## Bugs and oddities of the C++ firmware, ported as they are

- An empty battery on a board without SY6970: `enter_protection_mode` does nothing there, so the error tone repeats and the remote never
  sleeps for this reason.
- The result of `enter_protection_mode` is ignored in the power task. If the cut-off fails, the remote stays on and tries again.
- XPowersLib's `setSysPowerDownVoltage` writes the whole register with a wrong shift, which turns on the boost. The driver's next call
  (`disableOTG`) repairs that.
- A failed read of the SY6970 battery voltage gives 4844 mV, not "no value".
- `BAT_ADC_F` is 0 by default in the header, so the default of 3 in the `.c` file never applies.
- "Waiting for button release before sleep..." is logged every 10 ms.

## Gaps

- A charge profile that is queued after the wait for saves, or still waits in the radio session, is lost at power-off. In C this could also happen.
- The ADC board variant cannot be built for tests. Its code is tested through `adc_get_power_state_of` and `charge_driver_init_for`.

## Needs a remote

Nothing of this area has run on a device. The C++ list in `docs/charging.md` is the test plan. First:

1. Short tap in deep sleep: stays dark. 600 ms hold: starts. This covers the wake stub, the ULP and the pad holds.
2. Wake by USB, also after a power-off with USB connected and an unplug in between.
3. An active-high button (EXT0 for the charger).
4. Shipping mode and its failure notice.
5. Current in deep sleep, compared with the C++ firmware. Look for a core or a memory that stays on.
6. Power-off while the radio and the display are busy: does the other core disturb the way into sleep?
