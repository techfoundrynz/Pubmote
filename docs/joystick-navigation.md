# Joystick navigation

All pages work with a stick and one button, so you can use the remote with gloves. Touch always works too.

## The basics

| Do | To |
| --- | --- |
| Move the stick up or down | Go to the previous or next item. Hold it to go on: after 750 ms, then every 500 ms |
| Press the button | Use the item: press a button, turn a switch, start or end a change |
| Press twice | Go back |
| Hold for 1 second | Turn the remote off |

- **The stick needs a calibration first.** Until all its directions are calibrated, it does not move through the pages.
  Touch and the buttons work.
- **Nothing is marked at first.** The first move of the stick, or the first press, shows where you are and does
  nothing else. This starts again on each page. Touch alone never shows the mark. A double press works at once.
- **The way ends at the first and the last item.** Lists scroll along.
- **The arrow for "back" is above the first item.** Move up once to reach it.
- The menu and the pages with an arrow behind some lines remember their last item, until you leave them.

**Remotes with a stick for both directions** can also go left (previous) and right (next). On the keyboard, all four
directions move to the key in that direction. With one direction, the stick goes through all keys one after the
other.

## More buttons

**Menu > Settings > Inputs > Primary button** says what a double press of the power button does on the Stats page, and
what it does when you hold the second press. Some remotes have one or two more buttons, or a stick or wheel that can be
pressed. Each of them has its own page below that, also for a single and a long press:

| Role | On Stats | On the other pages |
| --- | --- | --- |
| Menu / back | Opens the menu | Goes back. In a game it leaves the game |
| Next stat | Shows the next of the other values, as a tap on them does | Nothing |
| C button, Z button | The board gets this button for as long as you hold yours | Nothing |
| Select | Only answers a dialog | As a press of the power button |
| None | Nothing | Nothing |

- A press acts at once if nothing else has a role. Otherwise it waits for the release, and for 0.18 s more if there is a
  double press.
- A double press is held from 0.18 s after the second press, and a long press takes one second. The remote vibrates
  again when they act.
- What C and Z do is up to the board. Float Accessories can sound a horn with one of them. The board gets them at once,
  also if the same button has other roles.
- A press of the power button is always C for the board, and only this button turns the remote on and off.
- The file of the board says what a new remote does, see [Adding a board](adding-a-board.md#2-write-the-board-file).

## What you feel and hear

On remotes with a vibration motor:

| Vibration | When |
| --- | --- |
| Click | You press the button, or tap something on the screen. A finger that scrolls or drags gives none |
| Light tick | The stick moves the mark to another item, or changes a value. None at the end of a list, and none for the first move, which only shows the mark |
| Soft buzz | You hold a key of the keyboard or the light on the Stats page, at the moment it acts |

Each action gives one vibration, and riding alerts come first. **UI haptics** under **Menu > Settings > Sound and
vibration** turns all vibrations off but the riding alerts, also those of start, power off and games.

**Connection alerts** has its own switch, on at first. The remote then vibrates and gives a sound, as far as it has the
parts:

| Connection | Sound | Vibration |
| --- | --- | --- |
| Connected | Two notes up | Double click |
| Reconnecting | The same low note twice | Soft bump |
| Disconnected, also by you, but not when the remote turns off | Two notes down | Strong buzz |

The alarm of a locked board has four notes and a long vibration, again and again. A short move of the locked board gives
three clicks. **Connection alerts** turns off this sound too, and **UI haptics** these vibrations.

## Changing a value

Press the button on a value. Its mark gets stronger. Now the stick changes it, and another press ends the change.

- Up and right give more, down and left give less.
- A choice from a list applies at once and goes back.
- **Page dots**: press, then down goes to the next page and up to the one before. Left and right work without a press.
- A double press ends the change first. The next one goes back.

## Single pages

- **Stats**: the stick controls the board, not the page. A double press opens the menu, unless you have
  [set it](#more-buttons) to something else. A tap on the middle or on the battery shows other values.
- **BMS**: hold the battery of the Stats page for 0.6 seconds to open this page, if the board has a BMS. The chart
  shows all cells. The longest and the shortest bar are blue, and a cell that is balancing has a yellow mark. Press on
  the values to scroll them. Nothing can be changed here.
- When you come back from the menu, the stick must first go to its middle before it controls the board again.
- **Dialogs** start on **Cancel**. While the remote is busy, it takes no input.
- **Calibration of the stick**: only the button works. It goes to the next step, and a double press goes back to the one
  before. Nothing changes until you save.
- **Motion**: lay the remote flat, and press **Set level**. This is only needed if raising the remote does not wake its
  screen.
- **Boards**: pressing on a board shows **Connect** and **Delete** below it. Delete asks first.
- **Board lights**: a tap on the light at the bottom of the Stats page turns the lights on or off, and holding it for
  0.6 seconds opens the page. The light is there if the board has lights set up, and yellow while they are on. A change
  applies at once, and the board saves it.
- **Board lock** in the menu locks a board with Float Accessories 4.7.0 or newer and Refloat, or unlocks it. It does
  not work while riding.
- **Board locked** covers all other pages while the board is locked. Hold **Hold to unlock** with a finger for a second,
  or with the button for half a second: held for a second, the button turns the remote off. **Close** leads to the other
  pages until the next alarm, and the Stats page then shows **LOCKED**, **MOVED** or **ALARM**.
- **Board alarm** is the same page in red, while someone moves the locked board. The remote rings and vibrates until you
  press **Stop alarm** or unlock the board. **Stop alarm** also stops that of the board, which stays locked and watches
  again after five seconds. All of this needs the remote to be on and in range. A remote that connects after the alarm shows **Board locked** with "Its alarm went off."
- **Refloat disabled** covers the other pages in the same way while Refloat is disabled without the lock, for example
  for the setup of a board. Refloat can be enabled again in VESC Tool.
- **About**: press five times on the version for [Extras](charging.md#extras-and-shipping-mode). Press on the values
  to scroll them.
- **Games** use stick and button themselves. To leave a game, press once, then press and hold for 0.4 seconds, until
  it buzzes. Or tap **Exit**. Holding for one second still turns the remote off.

## In the code

| Part | File in `firmware` |
| --- | --- |
| What an item does with a key | `slint/ui/navigation-focus.slint` |
| What stick and button do on each page | `crates/screens/src/ui/navigation.rs`, `crates/control/src/input_router.rs` |
| Clicks and ticks | `slint/ui/haptics.slint`, `crates/services/src/haptic.rs` |
| Presses, double presses, holds | `crates/core/src/button.rs`, `crates/control/src/remoteinputs.rs` |

The [simulator](simulator.md#controls) has keys for all of this. The tests run the real pages:

```sh
cd firmware
cargo test -p pm-ui
```
