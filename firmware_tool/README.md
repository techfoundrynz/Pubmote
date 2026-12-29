# Pubmote Firmware Tool

This tool is for end-user debugging and flashing of the Pubmote firmware, hosted on GitHub pages

## Float Accessories versions

The Float Accessories list needs no commit here for a new version. It comes from the
[`express_accessories` releases](https://github.com/techfoundrynz/express_accessories/releases)
through the API Worker, and a new release shows up within about a minute. A release is listed when:

- its tag is `float_accessories-v<version>`, such as `float_accessories-v4.4.1`
- it has the universal package `float_accessories-<version>.vescpkg`. The packages for a single
  chip are not listed
- it is not a draft. Pre-releases are listed, with a "Prerelease" badge

Versions up to 4.1.0 have no GitHub release. Their files are in `public/float_accessories` and
their entries in `src/utils/floatAccessories.ts`. If one of them gets a release, the list uses the
release, and the file and entry here can be removed.

If the Worker or GitHub cannot be reached, the tool lists only those older versions and links to
the releases page. See [docs/ota.md](../docs/ota.md) for the endpoint.
