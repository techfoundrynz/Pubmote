# Updates over the air

How a remote finds, loads and installs a new version, and the server behind it. How to publish a version is in
[Releases](releases.md).

- [On the remote](#on-the-remote)
- [The server](#the-server)
- [Limits against abuse](#limits-against-abuse)
- [Deploying the server](#deploying-the-server)
- [Not there yet: signed firmware](#not-there-yet-signed-firmware)

## On the remote

Open **Menu > About > Check for updates**. The remote ends its link to the board, because Wi-Fi needs the radio, and
brings it back when you leave the page.

1. **Next** connects to the saved Wi-Fi network. If there is none, **Set up Wi-Fi** opens the
   [Wi-Fi menu](wifi-menu.md).
2. The remote asks `https://api.pubmote.com` for the releases of its board.
3. You choose between the stable version and the prerelease. Each shows only if it is newer than the one you have.
   Nightly builds are not offered.
4. The remote loads the image straight from GitHub into the part of the flash that is not in use, and checks it.
5. Only then does it choose the new part for the next start. After any error, or if you go back before that, the old
   version stays.
6. **Reboot** starts the new version.

A download that breaks off fails and is not tried again by itself. Settings, pairing and games stay. Bootloader and
partition table do too, see [What an update does not replace](releases.md#what-an-update-does-not-replace).

Updates work in both directions between firmware 0.12 and newer versions. A remote never offers an older one, but
the web tool can write it over USB.

| Part | File in `firmware/crates` |
| --- | --- |
| Page and its steps | `screens/src/screens/update_screen.rs` |
| Release list, download, redirects | `net/src/update.rs`, `net/src/http.rs`, `net/src/tls` |
| Rules: allowed addresses, versions, progress | `core/src/update.rs` |
| Writing and checking the image | `storage/src/ota.rs` |

**Memory.** The release list must be shorter than 2 KB. HTTP reads 1 KB at a time for the list and 4 KB for the
image. TLS runs in a thread with 64 KB of stack in PSRAM, which exists only during an update.

**Certificates.** Each server must have a valid certificate from an authority that Mozilla trusts, also after a
redirect. The roots are in the firmware. We do not pin the certificate of a server, because it changes often. Dates
are not checked, because the remote has no clock. A redirect to plain HTTP is refused.

**Tests**: `cargo test -p pm-net` in `firmware`. `firmware/tests/tools/ota_from_cpp.py` runs real updates from and
to older releases in an emulator.

## The server

A Cloudflare Worker in `api/`. It reads the releases from GitHub with a token that only the Worker has, and keeps
the answer for 60 seconds for all boards. So a new release can take a minute to appear.

| Request | Answer |
| --- | --- |
| `GET /ota/v1/releases?board=<board>` | For remotes: `stable`, `prerelease` and `nightly`, each `null` or `{ "tag": "...", "url": "https://..." }` |
| `GET /ota/v1/releases?format=web` | For the web tool: the same three with all boards, dates and the `.zip` of each |
| `GET /ota/v1/download?tag=<tag>&asset=<file>` | A `.zip` or `.elf` of a release. Browsers cannot load these from GitHub themselves |
| `GET /ota/v1/symbols?tag=<tag>&board=<board>` | Where the `.elf` of exactly this version and board is, also for old releases. 404 if there is none |
| `GET /float-accessories/v1/releases` | For the web tool: the [Float Accessories](https://github.com/techfoundrynz/express_accessories/releases) versions |

- **Stable** is the latest release on GitHub. **Prerelease** and **nightly** come from the two newest releases.
- A file belongs to a board if its name starts with `<board>-`. Remotes get the `.bin`, the web tool the `.zip`.
- **Do not change the answer for remotes.** All remotes that are out there read it.
- **Float Accessories** come from the releases of `techfoundrynz/express_accessories`, so a new version needs no commit
  here. Drafts, other packages of that repository and releases without the package for all chips are left out. The
  browser downloads the files from GitHub itself. `variants` has only the package for all chips, as older web tools
  offer everything in it. The packages for a single chip are in `chips`.

| Status | Meaning |
| --- | --- |
| 400 | Wrong question |
| 404 | No such file or symbols |
| 429 | Too many requests |
| 502 | GitHub does not answer, or not as expected |
| 503 | The token is missing |

## Limits against abuse

The server is public, as the files on GitHub are.

- 60 requests per minute from one address, at each location of Cloudflare. After that it answers 429 with
  `Retry-After: 60`. This is a rough limit and does not identify devices.
- It only hands out files of releases of this repository. The address must be a plain HTTPS address on GitHub, and
  fit the file.
- The remote checks this again: only `.bin` files of releases of this repository can start an update.

## Deploying the server

The workflow **Cloudflare Worker** checks types, style, tests and the build for each pull request that changes
`api/`. On `master` it also deploys. It needs three secrets of the repository:

| Secret | For |
| --- | --- |
| `RELEASES_AUTH_TOKEN` | Reading the releases on GitHub. The workflow copies it into the Worker |
| `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID` | Deploying |

After a deployment, ask for the release list of a board to see that it works.

> [!WARNING]
> Firmware before 0.9.14 asks GitHub itself, with a token of its own. If that token is revoked, these remotes find no updates any
> more and need USB.

By hand, in `api`: `pnpm exec wrangler secret put RELEASES_AUTH_TOKEN`, then `pnpm run deploy`.

To develop, run `pnpm run dev` in `api`, and start the web tool with `VITE_API_BASE_URL=http://127.0.0.1:8787`.
Tests: `pnpm test` and `pnpm run typecheck`. A firmware for another server is built with `API_BASE_URL=<address>` in
the environment.

## Not there yet: signed firmware

The remote trusts HTTPS and the address, but does not check a signature. Whoever can publish a release here can
update all remotes.

ESP-IDF knows
[signed images without Secure Boot](https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/security/secure-boot-v2.html#signed-app-verification-without-hardware-secure-boot),
which would fit. It needs:

- a key for the release workflow, with a backup. If it is lost, no remote can be updated over the air any more.
- a check of the signature in `storage/src/ota.rs`.
- a release that is tested on remotes: signed images install, changed or unsigned ones do not, and USB still works.

A remote that checks signatures cannot go back to an unsigned version over the air. Do not mix this with hardware
Secure Boot, which burns fuses and cannot be undone.
