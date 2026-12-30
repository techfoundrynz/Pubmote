# Pubmote Firmware Tool

This tool is for end-user debugging and flashing of the Pubmote firmware, hosted on GitHub pages

## Float Accessories versions

The Float Accessories list needs no commit here for a new version. It comes from the
[`express_accessories` releases](https://github.com/techfoundrynz/express_accessories/releases)
through the API Worker, and a new release shows up within about a minute. A release is listed when:

- its tag is `float_accessories-v<version>`, such as `float_accessories-v4.4.1`
- it has the universal package `float_accessories-<version>.vescpkg`
- it is not a draft. Pre-releases are listed, with a "Prerelease" badge

Packages for a single chip are named `float_accessories_<chip>-<version>.vescpkg`, such as
`float_accessories_esp32s3-4.4.1.vescpkg`. A new `esp32…` chip shows up by itself. The user chooses the
chip once for all versions. A version without a package for it offers the universal one and says so. A
version with only the universal package needs no choice.

The tool shows the date of the tagged commit. If the Worker or GitHub cannot be reached, it links to
the releases page. See [docs/ota.md](../docs/ota.md) for the endpoint.
