# Pets

A pet is a small animated figure that reacts to the remote and the vehicle. **Pets**, the last item of the hidden page
[Extras](charging.md#extras-and-shipping-mode), has a gallery with all pets of [codex-pets.net](https://codex-pets.net).
Nothing is installed from the start.

- **Browse** opens the gallery. It needs the network that is saved in the [Wi-Fi menu](wifi-menu.md).
- Swipe or use the arrows at the sides for the next pet. A tap on the pet shows its next animation: idle, run right,
  run left, wave, jump, failed, waiting, working, review.
- While a pet loads, a bar shows how much of it is there.
- **Apply** puts the pet on the main screen. Until then the old one stays, also when a download or the save fails. For
  the pet that is on the main screen, the button says **Installed**.
- **Hide** and **Show** are for the installed pet, and its state is below the title. They need no Wi-Fi and keep the link
  to the board.

## What it does

| When | Animation |
| --- | --- |
| Not connected, or connected and standing | idle |
| Connecting, or searching for the lost board | waiting |
| Riding, from 1 km/h | run right, faster from 10 and from 20 km/h |
| Riding backwards | run left, in the same three steps |
| The remote charges, or is charged | working, review |

Some things it shows once, and then goes on with the table above. If several happen together, the first one wins:

| When | Animation |
| --- | --- |
| The board shows a warning | failed, and then the pet is hidden until the warning ends |
| The battery of the board or of the remote has 20 % or less | failed, once for each connection or charge |
| The link is lost, or nobody answers | failed |
| Connected | wave, twice |
| A tap on the pet | jump |

It is on the main screen, on the charge screen, and on the Pets page. On the main screen it is dimmed. Only the speed
can be in front of it, all other texts keep a black background. A warning appears at once, the pet never delays it. A
tap on a value or a swipe that starts on the pet works as without it. In pocket mode it stands still. It is hidden while
a page moves, and stops below a dialog and while the charge screen is dark.

## Wi-Fi and the board

The remote has one radio. **Browse ends the link to your board**, opening the page does not. Leaving the page starts
the link again, as on the Wi-Fi page. If that fails, the page stays open, and Back tries again.

Turning pages fast loads only the last one: the remote waits until a page stays for 150 ms. A download that is no longer
wanted stops after at most 4 KB.

## Server

The [Worker](ota.md) at `api.pubmote.com` gets the pictures from codex-pets.net, because the remote has no decoder for
them. [Cloudflare Images](https://developers.cloudflare.com/images/optimization/transformations/transform-via-workers/)
makes them small and finds 256 colors for each. The Worker only unpacks that PNG. A new pet takes about 3 ms, and the free
plan of Cloudflare [allows](https://developers.cloudflare.com/workers/platform/limits/) 10 ms.

| Address | Answer |
| --- | --- |
| `/pets/catalog?page=1&pageSize=1` | `{"page":1,"pages":3781,"pets":[{"id":"...","name":"..."}]}`, one pet on each page |
| `/pets/<id>.pet` | The pet, 180,752 bytes, kept for a day in the cache of Cloudflare |

A `.pet` file has a header of 16 bytes, then 256 colors, then 384 x 468 pixels with one byte each, the number of the
color. A color is red, green, blue and alpha, one byte each. The first three are already multiplied with alpha.

| Offset | Value |
| --- | --- |
| 0 | `PMPET02` and a zero |
| 8, 10 | Width and height of a frame: 48, 52 |
| 12 | Rows: 9. Each is one animation of up to 8 frames |
| 14 | Colors: 256 |

Numbers have two bytes, the low one first. The two extra rows of newer sheets are left out. A name that is not ASCII
is replaced with the id, because the fonts of the remote have no other characters.

- Changes in `api` go to the server when they are merged to `master`. **The Worker must be there before a firmware with
  this page is released.**
- The free plan of Cloudflare Images has
  [5,000 new pictures](https://developers.cloudflare.com/images/pricing/) a month, and codex-pets.net about 3,800 pets.
  After that, new pets answer 503 until the next month, and nothing is charged. A second size of the pictures would
  double the count.
- If Cloudflare does not convert a picture, the answer is 502, and the reason is in the logs of the Worker. The
  [numbers](https://developers.cloudflare.com/images/reference/troubleshooting/) are Cloudflare's. No failure is kept
  in the cache.
- `wrangler dev` does not convert pictures, so a `.pet` file only comes from a deployed Worker.
- To try another server, build with the environment variable `API_BASE_URL`. It must have `https` and a certificate that
  the remote trusts.

## Memory and flash

| When | PSRAM |
| --- | --- |
| No pet, or hidden | nothing |
| Pet installed | 181 KB, and 10 KB for the shown frame |
| Gallery | 181 KB more. Another 181 KB for a moment during Apply |

The file stays in memory as it is, and only the shown frame gets its colors. Its place in flash is the partition
`littlefs`, in `/pets/slot0` or `/pets/slot1`, together 362 KB. A new pet goes into the file that is not in use. The
value `pet` in NVS then selects it, and has the name and whether it is shown. So a power loss leaves the old pet. The
remote never formats the partition. If it is empty or broken, Apply fails: write `littlefs.bin` as in
[Installable games](installable-games.md#install).

## In the code

| Part | File in `firmware` |
| --- | --- |
| What it does when | `crates/core/src/pet_player.rs` |
| Showing it | `crates/screens/src/ui/pet.rs`, `slint/ui/pet.slint`, `slint/ui/stats.slint`, `slint/ui/charge.slint` |
| Pets page | `slint/ui/pets.slint`, `crates/screens/src/screens/pets_screen.rs` |
| Download, on the TLS thread of the update | `crates/net/src/pets.rs` |
| Format and list | `crates/core/src/pets.rs` |
| Installed pet | `crates/services/src/pet_store.rs` |
| Worker | `../api/src/pets.ts` |

To see a `.pet` file in the [simulator](simulator.md): `python firmware/simulator/simulator.py --new --pet <file>`.

Tests: `crates/core/tests/pet_player_test.rs`, `crates/core/tests/pets_test.rs`, `crates/screens/tests/screens/pet.rs`,
`crates/screens/tests/network_screens.rs`, `crates/net/tests/pets.rs`, `crates/services/tests/pet_store.rs` and
`../api/tests/pets.test.ts`.
