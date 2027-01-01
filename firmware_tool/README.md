# Pubmote Firmware Tool

This tool is for end-user debugging and flashing of the Pubmote firmware, hosted on GitHub pages

## Docs

The tool shows the guides of the repository at `/docs/`. `docs.json` lists them, with their address, title and group. A
new file under `docs` belongs there too, or the tests fail. A broken link or a missing picture fails the build.

The pages are in `src/routes`. [TanStack Start](https://tanstack.com/start) writes each one as an HTML file to
`dist/client`.

`/START` leads to the setup guide. The QR code on the remote holds this address, so it must always work.

## Float Accessories versions

The Float Accessories list needs no commit here for a new version. It comes from the
[`express_accessories` releases](https://github.com/techfoundrynz/express_accessories/releases)
through the API Worker, and a new release shows up within about a minute. A release is listed when:

- its tag is `float_accessories-v<version>`, such as `float_accessories-v4.4.1`
- it has the universal package `float_accessories-<version>.vescpkg`
- it is not a draft. Pre-releases are listed, with a "Prerelease" badge

Packages for a single chip are named `float_accessories_<chip>-<version>.vescpkg`, such as
`float_accessories_esp32s3-4.4.1.vescpkg`. A new `esp32…` chip shows up by itself. The user chooses the
chip once for all versions. A version with only the universal package needs no choice, but does not run on
the ESP32 and ESP32-S31.

The tool shows the date of the tagged commit. If the Worker or GitHub cannot be reached, it links to
the releases page. See [docs/ota.md](../docs/ota.md) for the endpoint.

### Finding the chip

- **Look it up** works in every browser and without the board. The boards and their chips are in
  `src/utils/vescBoards.ts`. Only add a board if a source proves its chip, and name the source there.
- **Ask the board** connects over Web Bluetooth or Web Serial and only reads. It asks for the firmware
  version, and a VESC Express for `(sysinfo 'hw-target)`. Behind a motor controller, it looks for a
  VESC Express on CAN. A motor controller is never asked for its chip. Firmware without `hw-target` is
  known by the name of its hardware.

### Installing from the page (experimental)

The page can write a downloaded package to a VESC Express, over Web Bluetooth or Web Serial. **This is
not tested on real boards yet.** The browser cannot fetch the package itself, as GitHub does not allow
that for release files, so the user chooses the file.

- It follows VESC Tool: erase, write in parts of 384 bytes, check, start. The app page comes first, then
  the code.
- It only writes to the connected device itself, never over CAN. That device must be a VESC Express that
  reports the chip of the package.
- The firmware checks the checksum of what is in the flash before the package starts. If the connection
  breaks, no package runs, but the firmware still works and the package can be installed again.
