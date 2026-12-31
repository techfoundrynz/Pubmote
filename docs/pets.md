# Pets

A pet is a small animated figure that reacts to the remote and the vehicle. **Pets**, the last item of the hidden page
[Extras](charging.md#extras-and-shipping-mode), has a gallery with all pets of [codex-pets.net](https://codex-pets.net).
Nothing is installed from the start.

- **Browse** opens the gallery, with the most popular pets first. It needs the network that is saved in the
  [Wi-Fi menu](wifi-menu.md).
- **Search** in the gallery only shows the pets that fit to a word. Without a word, or with **Show all** if there is no
  such pet, all are there again.
- Swipe or use the arrows at the sides for the next pet. A tap on the pet shows its next animation: idle, run right,
  run left, wave, jump, failed, waiting, working, review.
- While a pet loads, the button at the bottom shows how much of it is there. The first animation shows before that, but
  **Apply** needs all of it.
- **Apply** puts the pet on the main screen. Until then the old one stays, also when a download or the save fails. For
  the pet that is on the main screen, the button says **Installed**.
- **Hide** and **Show** are for the installed pet. Its name is below the title, or "Hidden". They need no Wi-Fi and keep the link
  to the board.

## What it does

It is on the main screen, on the charge screen, below the last item of the menu, and on the Pets page.

During a ride it is dimmed, in the middle, and only the speed is in front of it. When the board stands for
2.5 seconds, or is not connected, the pet has the main screen: at full brightness, and on a round screen without the
speed. With the first movement or a warning, the speed is back at once. If the link is lost during a ride, the speed
stays until the board answers again or the remote gives up.

| When | Animation |
| --- | --- |
| Not connected, or connected and standing | idle |
| Connecting, or searching for the lost board | waiting, and a few steps every 8 seconds |
| Riding, from 1 km/h | run right, faster from 10 and from 20 km/h |
| Riding backwards | run left, in the same three steps |
| The remote charges, or is charged | working, review |
| Nobody touches the remote for 45 seconds | goes back to the middle, then idle at half the pace with "zZz" |
| **Shutdown** is selected in the menu, with the stick or button | failed, with "Bye?" |

Some things it shows once, and then goes on with the table above. If several happen together, the first one wins:

| When | Animation | Bubble |
| --- | --- | --- |
| The board shows a warning | failed, and then the pet is hidden until the warning ends | |
| The battery of the board or of the remote has 20 % or less | failed, once for each connection or charge | Low! |
| The link is lost, or nobody answers | failed | ? |
| Connected | wave, twice | Hi! |
| The remote is charged | jump | Full! |

It also answers the user. During a ride, only a tap on the pet does something:

| What the user does | What the pet does |
| --- | --- |
| Tap the pet | jump. The third tap within 2.5 seconds: wave with "!" |
| Tap beside the pet | walks there, and waves |
| Tap a value | walks to its side and looks, while the value changes as without a pet |
| Move the stick while no board is connected | walks left or right, up is a jump |
| Pick up the remote, or tap it twice, after a long rest or with a dark charge screen | wave with "!" |

There are no bubbles during a ride. A warning appears at once, the pet never delays it. A tap on a value or a swipe that
starts on the pet works as without it. In pocket mode it stands still. It stops below a dialog and while the charge
screen is dark, and in the menu while it is out of view. The dimmed pet is hidden while a page moves.

## Wi-Fi and the board

The remote has one radio. **Browse ends the link to your board**, opening the page does not. Leaving the page starts
the link again, as on the Wi-Fi page. If that fails, the page stays open, and Back tries again.

Turning pages fast loads only the last one: the remote waits until a page stays for 150 ms. A download that is no longer
wanted stops after at most 4 KB.

## Server

The [Worker](ota.md) at `api.pubmote.com` gets the pictures from codex-pets.net, because the remote has no decoder for
them, only for PNG. [Cloudflare Images](https://developers.cloudflare.com/images/optimization/transformations/transform-via-workers/)
makes them as large as the remote shows them, and finds 256 colors for each. The Worker only checks that PNG, because the
free plan of Cloudflare [allows](https://developers.cloudflare.com/workers/platform/limits/) 10 ms.

| Address | Answer |
| --- | --- |
| `/pets/catalog?page=1&pageSize=1&q=cat` | `{"page":1,"pages":351,"pets":[{"id":"...","name":"..."}]}`, one pet on each page, or 404 if there is none. Without `q` it has all |
| `/pets/<width>/<id>.png` | The pet with frames of this width, 200 to 800 KB, kept for a day in the cache of Cloudflare |

The PNG has 8 bits, a palette, and is not interlaced. Each of its 9 rows is one animation of up to 8 frames. Newer sheets
have two more rows, which the remote leaves out. A frame has the size that it has on the screen, so nothing is enlarged:

| Screen | Frame |
| --- | --- |
| 240 x 240, round | 72 x 78 |
| 466 x 466, round | 156 x 169 |
| 410 x 502 | 168 x 182 |

The server has all widths that are a multiple of 12, up to the 192 x 208 of codex-pets.net. `PET_FRAME` in
`crates/core/src/pets.rs` chooses one for the screen. A name that is not ASCII is replaced with the id, because the fonts
of the remote have no other characters.

- Changes in `api` go to the server when they are merged to `master`. **The Worker must be there before a firmware with
  this page is released.**
- The free plan of Cloudflare Images has
  [5,000 new pictures](https://developers.cloudflare.com/images/pricing/) a month, and codex-pets.net about 3,800 pets.
  Each size of a pet counts. After that, new pets answer 503 until the next month, and nothing is charged.
- If Cloudflare does not convert a picture, the answer is 502, and the reason is in the logs of the Worker. The
  [numbers](https://developers.cloudflare.com/images/reference/troubleshooting/) are Cloudflare's. No failure is kept
  in the cache.
- `wrangler dev` does not convert pictures, so a picture only comes from a deployed Worker.
- To try another server, build with the environment variable `API_BASE_URL`. It must have `https` and a certificate that
  the remote trusts.

## Memory and flash

| When | PSRAM |
| --- | --- |
| No pet, or hidden | nothing |
| Pet installed, 466 x 466 | 1.5 MB, and 105 KB for the shown frame. While it is read after the start, its file too |
| Gallery | The same for its pet, and the file. The installed one is not in memory until the gallery closes |

The pixels are in memory without the frames that no animation uses, and only the shown frame gets its colors. The PNG is
in the partition `littlefs`, in `/pets/slot0` or `/pets/slot1`. A new pet goes into the file that is not in use. The value
`pet` in NVS then selects it, and has the name, the id and whether it is shown. Then the other file is deleted. So a power
loss leaves the old pet. Only if both do not fit next to the games, the old one is deleted first.

The remote never formats the partition. If it is empty or broken, Apply fails: write `littlefs.bin` as in
[Installable games](installable-games.md#install).

## In the code

| Part | File in `firmware` |
| --- | --- |
| What it does when | `crates/core/src/pet_player.rs` |
| Showing it | `crates/screens/src/ui/pet.rs`, `slint/ui/pet.slint`, `slint/ui/stats.slint`, `slint/ui/charge.slint`, `slint/ui/menu.slint` |
| Pets page | `slint/ui/pets.slint`, `crates/screens/src/screens/pets_screen.rs` |
| Download, on the TLS thread of the update | `crates/net/src/pets.rs` |
| Format and list | `crates/core/src/pets.rs` |
| Installed pet | `crates/services/src/pet_store.rs` |
| Worker | `../api/src/pets.ts` |

To see such a PNG in the [simulator](simulator.md): `python firmware/simulator/simulator.py --new --pet <file>`.

Tests: `crates/core/tests/pet_player_test.rs`, `crates/core/tests/pets_test.rs`, `crates/screens/tests/screens/pet.rs`,
`crates/screens/tests/network_screens.rs`, `crates/net/tests/pets.rs`, `crates/services/tests/pet_store.rs` and
`../api/tests/pets.test.ts`.
