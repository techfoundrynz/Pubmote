# Settings console

The commands `settings` and `save_settings` read and change the settings over USB. The web tool uses them, and so
can you, see [Development](development.md#log-and-console).

The firmware describes its settings itself: names, limits, choices. The web tool builds its page from that. It has
no list of its own, so it fits each version and each board.

- [Reading](#reading)
- [Saving](#saving)
- [What a save does](#what-a-save-does)
- [Backups](#backups)
- [Adding a setting](#adding-a-setting)
- [In the web tool](#in-the-web-tool)
- [Tests](#tests)

## Reading

```text
settings [id]
```

The answer is one line of JSON:

| Member | Content |
| --- | --- |
| `kind` | `settings` |
| `version` | `SETTINGS_VERSION`, today 1. It goes up when the format or the meaning of a setting changes |
| `fields` | A description of each setting, see below |
| `values` | The value of each setting |
| `warning` | A warning about the pins, or empty |
| `id` | The id from the request, if there was one |

Each field has `key`, `label`, `group`, `description`, `type` and `readOnly`, and more for its type:

| `type` | More members | Value |
| --- | --- | --- |
| `string` | `maxBytes` in UTF-8, `secret` | Text |
| `range` | `min`, `max`, `color` (a colour as 0xRRGGBB) | Integer |
| `integer` | `options`: a list of `value` and `label` | One of the values |
| `list` | `maxItems`, `items`: the fields of one entry | List of objects |

- The choices for pins are those of the board.
- The modes for dimming, HBM and LED only appear if the board has the parts for them.
- **`readOnly`** marks calibration and paired boards. The web tool shows them, but only changes them when it
  restores a backup. You set them on the remote.
- `stick_expo` is in hundredths, `imu_offset_x` and so on in thousandths.

## Saving

```text
save_settings <json> [id]
```

The JSON is an object with the settings that change. It must be **one argument**: put it in quotes, and a backslash
before each quote and each backslash inside.

```text
save_settings "{\"bl_level\":200,\"js_x_gpio\":-1}"
```

The answer is one line: `kind` is `settings_result`, with `version`, `ok`, and `error` if `ok` is false.

- **The line has at most 2047 bytes.** The web tool splits larger changes into several commands.
- **Only ASCII arrives.** The console drops other letters. In JSON you can write them as `\u00e9`, with two
  backslashes in the command.
- **The id** has 1 to 32 letters, digits, `_` or `-`. The answer repeats it, so a late answer is not taken for that
  of a newer request.
- Unknown or double settings, wrong values, NUL and deeper nesting give an error.

## What a save does

**The remote checks everything first.** If one value is wrong, it changes nothing.

Then it saves and applies in this order: pins, calibration of the stick, calibration of the motion sensor, paired
boards, then the others. A changed pin resets the calibration of its axis, so a calibration from the same command
must come after it.

- A new value works at once. The start-up sound plays at the next start.
- Pins and their calibration are saved together in one record. A power loss cannot mix old and new.
- **If the flash fails half-way, the changes before that stay.** The answer says so. Read the settings again.
- If the paired boards change, the remote connects to the default board, or disconnects if there is none.

## Backups

**Save config backup** in the web tool writes all values to a JSON file, **with the Wi-Fi password and the pairing
codes**. **Restore config backup** reads the settings of the remote, puts in what fits from the file, and shows the
result before you save.

- Settings that are not in the backup keep their value.
- Unknown settings, and values that the remote does not allow, are left out and listed.
- The file has `"format": "pubmote-settings"` and the version of the settings. If `SETTINGS_VERSION` goes up, add a
  step to `migrations` in `firmware_tool/src/services/settingsBackup.ts`.

## Adding a setting

1. Add it to `DeviceSettings` in `firmware/crates/settings/src/types.rs`, and a setter in `state.rs`.
2. Add a line to `fields()` in `schema.rs`: key, texts, choices, how to read and apply it. Storage, limits, console
   and web tool all follow from this line.
3. Load it in `records.rs`, with a default for remotes that do not have it yet.
4. If it is on the Settings page, add it to `firmware/slint/ui/settings.slint` and
   `crates/screens/src/screens/settings_screen.rs`.

**Never change a key or the meaning of a value.** Remotes and backups that are out there have them. How each record
is stored is checked with data from older firmware, see [Testing](testing.md).

| Part | File in `firmware/crates` |
| --- | --- |
| Description, checks, saving | `settings/src/schema.rs` |
| The two commands | `services/src/settings_console.rs` |
| Records in the flash | `settings/src/records.rs`, `settings/src/store.rs` |
| Which pins are possible | `settings/src/input_pins.rs` |

## In the web tool

The code is in `firmware_tool/src/services`: `settingsProtocol.ts`, `settingsBackup.ts` and `espService.ts`.

- Commands wait for each other, also those for auto-complete and for information about the device.
- If you cancel, the tool still reads the old answer up to the next prompt before it sends something new.
- If no prompt comes within 7 seconds, the tool sends an empty line before the next command and waits until no more
  prompts come. If none comes within 3 seconds, that command fails as busy. The connection stays open.
- After a save it reads the settings again, also after an error.

## Tests

In `firmware`:

```sh
cargo test -p pm-services --test settings_console --test settings_golden --test console
cargo test -p pm-settings
```

In the main folder, for the web tool:

```sh
pnpm --filter @pubmote/firmware-tool test
pnpm --filter @pubmote/firmware-tool typecheck
```

[Testing](testing.md) also explains how to run the tests of the web tool against the settings code of the firmware.
