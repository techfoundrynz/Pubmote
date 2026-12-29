# Releases

- [Make a release](#make-a-release)
- [Nightly builds](#nightly-builds)
- [Builds of a pull request](#builds-of-a-pull-request)
- [Files](#files)
- [Who reads the file names](#who-reads-the-file-names)
- [What an update does not replace](#what-an-update-does-not-replace)

The boards of a release are those with `release = true` in `firmware/boards/<board>.toml`:

```sh
python firmware/tools/boards.py              # the boards of a release
python firmware/tools/boards.py --version    # the version
```

## Make a release

1. Do the [hardware tests](hardware-tests.md) if start, power, radio or control changed.
2. Change `firmware/VERSION`, for example to `0.13.1`. It has three numbers and nothing else. Remotes compare them,
   so a version can never get lower.
3. Bring the change to `master`. The version must change in the last commit of the push, because the workflow only
   compares that commit with its parent. A merged pull request is fine.

The workflow **Publish Release** (`release.yml`) then does the rest:

1. It builds an image for each board of a release, with the variant `release`.
2. It makes the tag `v<version>` and a GitHub release with notes and the [files](#files) of all boards. If one board
   does not build, there is no release.
3. It builds the browser simulator for the tag. **Publish simulator previews** then puts it at
   `https://pubmote.com/simulator/releases/v<version>/`.

**The release is a prerelease at first.** Remotes offer it on the Update page with "(Prerelease)", and the web tool
marks it too. When it has proved good, edit it on GitHub: remove "pre-release" and set it as the latest release. Now
it is the stable version for everybody.

You can also start the workflow by hand. `force_run` releases without a change of the version, for example after a
failed run. `custom_version` sets another tag. It does not change the version in the firmware or in the file names,
so avoid it for a normal release.

## Nightly builds

The workflow **Nightly Builds** runs each night at 23:30 UTC, if `master` has changed since the last one. It builds
the boards of a release with the variant `nightly`, deletes the old release `nightly` and makes a new one. A failed
build leaves the old one in place.

Nightly builds are in the web tool. Remotes do not offer them.

## Builds of a pull request

**Firmware CI** builds every board for each pull request that changes the firmware. The images are artifacts of the
run for 14 days, with the variant `ci`.

A comment `/build <board>` in a pull request starts **PR Build Request**, which answers with a link to an image of
the variant `qa`. **Today it builds the default branch, not the pull request.** Use the artifacts of Firmware CI to
test a change.

## Files

| File | In | Content |
| --- | --- | --- |
| `<board>-v<version>.release.zip` | release | Everything that the web tool writes |
| `<board>-v<version>.release.bin` | release | The application, for updates over the air |
| `<board>-v<version>.release.elf` | release | Names and lines of the code, to read [crashes](development.md#crashes) |
| `<board>-v<version>.nightly.zip`, `.nightly.bin` | nightly | The same as above. The `.elf` is only in the `.zip` |

The `.zip` contains:

| File | Written to |
| --- | --- |
| `bootloader.bin` | `0x0` |
| `partitions.bin` | `0x8000` |
| `firmware.bin` | `0x10000`. The same as the `.bin` next to the `.zip` |
| `littlefs.bin` | The partition `littlefs`: the games |
| `firmware.elf` | Not written. The web tool uses it to decode a backtrace |

## Who reads the file names

**Do not change the names.** Remotes that people already have find their update with them:

| Reader | How it finds a file |
| --- | --- |
| Update server (`api/src/ota.ts`) | The name starts with `<board>-` and ends with `.bin` (updates), `.zip` (web tool) or `.elf` (crashes). It takes the first match |
| Remotes (`firmware/crates/core/src/update.rs`) | Ask the server with the name of their board. They only accept an address of a release of this repository that ends with `.bin` |
| Web tool (`firmware_tool`) | Gets the list from the server. In the `.zip`, it looks for the names of the table above |

This leads to three rules:

- **Never publish a `.merged.bin`.** It also starts with the board and ends with `.bin`, so a remote could take it
  for the application.
- **Never rename a board** that has a release.
- **No board name may be the start of another one followed by `-`.** A test checks this.

The server looks at the latest stable release and at the two newest releases of any kind. It keeps the answer for
one minute, so a new release can take that long to appear. [Updates over the air](ota.md) describes the server.

## What an update does not replace

An update over the air writes only the application. Bootloader, partition table, settings and games stay. So:

- The firmware must start from the bootloaders of all older releases, and `firmware/partitions.csv` cannot change.
- It must read the settings of all older versions.
- A new application counts as good at once. If it does not start, the remote does not go back by itself. Only USB
  helps then. This is why a release starts as a prerelease.

The web tool writes bootloader, partition table and games too.
