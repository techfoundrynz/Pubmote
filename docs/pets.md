# Pets

A pet is a small animated figure behind the numbers of the main screen. **Menu > Pets** has a gallery with all pets
of [codex-pets.net](https://codex-pets.net). Nothing is installed from the start.

- **Browse** opens the gallery. It needs the network that is saved in the [Wi-Fi menu](wifi-menu.md).
- Swipe or use the arrows at the sides for the next pet. A tap on the pet shows its next animation: idle, run right,
  run left, wave, jump, failed, waiting, working, review.
- **Apply** puts the pet on the main screen. Until then the old one stays, also when a download or the save fails.
- **Hide** and **Show** are for the installed pet. They need no Wi-Fi and keep the link to the board.

On the main screen the pet has 60 % opacity. It runs while the vehicle moves, and stands still in pocket mode. It is
hidden while a page moves and while the board shows a warning.

## Wi-Fi and the board

The remote has one radio. **Browse ends the link to your board**, opening the page does not. Leaving the page starts
the link again, as on the Wi-Fi page. If that fails, the page stays open, and Back tries again.

Turning pages fast loads only the last one: the remote waits until a page stays for 150 ms. A download that is no longer
wanted stops after at most 4 KB.

## Server

The [Worker](ota.md) at `api.pubmote.com` gets the pictures from codex-pets.net and makes them small, because the
remote has no decoder for them.

| Address | Answer |
| --- | --- |
| `/pets/catalog?page=1&pageSize=1` | `{"page":1,"pages":3781,"pets":[{"id":"...","name":"..."}]}`, one pet on each page |
| `/pets/<id>.pet` | The pet, 718,864 bytes, kept for a day in the cache of Cloudflare |

A `.pet` file has a header of 16 bytes and then 384 x 468 pixels of red, green, blue and alpha, one byte each:

| Offset | Value |
| --- | --- |
| 0 | `PMPET01` and a zero |
| 8, 10 | Width and height of a frame: 48, 52 |
| 12 | Rows: 9. Each is one animation of up to 8 frames |
| 14 | Milliseconds for each frame: 260 |

Numbers have two bytes, the low one first. The two extra rows of newer sheets are left out. A name that is not ASCII
is replaced with the id, because the fonts of the remote have no other characters.

- Changes in `api` go to the server when they are merged to `master`. **The Worker must be there before a firmware with
  this page is released.**
- One conversion takes much more than the 10 ms of CPU time that the free plan of Cloudflare
  [allows](https://developers.cloudflare.com/workers/platform/limits/). It needs a paid plan.
- To try another server, build with the environment variable `API_BASE_URL`. It must have `https` and a certificate that
  the remote trusts.

## Memory and flash

| When | PSRAM |
| --- | --- |
| No pet, or hidden | nothing |
| Pet on the main screen | 160 KB |
| Gallery | 720 KB more, for all nine animations. Up to 160 KB more for a moment during Apply |

The installed pet only has the two animations of the main screen. Its pixels are in the partition `littlefs`, in
`/pets/slot0` or `/pets/slot1`, together 312 KB. A new pet goes into the file that is not in use. The value `pet` in NVS
then selects it, and has the name and whether it is shown. So a power loss leaves the old pet. The remote never
formats the partition. If it is empty or broken, Apply fails: write `littlefs.bin` as in
[Installable games](installable-games.md#install).

## In the code

| Part | File in `firmware` |
| --- | --- |
| Pages | `slint/ui/pets.slint`, `slint/ui/pet.slint`, `slint/ui/stats.slint`, `crates/screens/src/screens/pets_screen.rs` |
| Download, on the TLS thread of the update | `crates/net/src/pets.rs` |
| Format and list | `crates/core/src/pets.rs` |
| Installed pet | `crates/services/src/pet_store.rs` |
| Worker | `../api/src/pets.ts` |

Tests: `crates/screens/tests/network_screens.rs`, `crates/net/tests/pets.rs`, `crates/services/tests/pet_store.rs`,
`crates/core/tests/pets_test.rs` and `../api/tests/pets.test.ts`.
