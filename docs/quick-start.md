# Getting started

From a new remote to the first ride: install the firmware, calibrate the stick, and pair the remote with your board.

You need:

- A Pubmote remote. If you still have to build it, see the [Leaf Blaster](builds/leaf-blaster.md), the
  [Snowmote 2](builds/snowmote2.md), or the [parts](/README.md#hardware-prerequisites)
- A board with a VESC and a VESC Express, both with firmware 6.05 or newer
- VESC Tool
- A USB cable that also carries data, and Chrome or Edge on a computer

## Install the firmware

1. Connect the remote to your computer.
2. Open [pubmote.com](https://pubmote.com/) and press **Connect**. Choose the port of the remote.
3. Choose the firmware for your remote and press the button to flash it. Leave the cable in until it is done.
   For the Leaf Blaster and the Snowmote 2, choose **Leafblaster**. There are two, one for each display they come with: if
   the screen stays dark or the picture is shifted, take the other.

The remote then restarts and welcomes you with a QR code that leads to this page. **Calibrate** starts the next step.
**Later** closes it until the next start. You find the code again on the second page of **Menu > About**.

## Calibrate the stick

To do it again later, swipe down on the main screen to open the menu, and tap **Settings**, **Inputs** and
**Calibrate stick**. It has four steps, and **Next** goes to the following one:

1. **Center**: let go of the stick, and wait for the green ring.
2. **Range**: push the stick as far as it goes, in all directions. Each arrow turns green once its side is found.
3. **Deadzone**: push the stick and let go, a few times. The remote ignores movements as small as the blue part.
4. **Test**: the picture shows what your board will get. Up must go up. Then tap **Save**.

If up and down are the wrong way round, turn on **Invert stick** on the Inputs page. **Stick curve** makes the stick finer
around the center.

![The steps of the calibration on the remote](images/remote-calibration.webp)

## Change the settings

**Menu > Display** has everything about the screen, and **Menu > Settings** the rest. An arrow behind a line opens a page
or a list. All other lines change with each tap. Changes apply at once, and the remote saves them.

![The settings on the remote](images/remote-settings.webp)

## Prepare the board

1. Install Float Accessories on your VESC Express. [pubmote.com](https://pubmote.com/) has the package and the steps, under
   **Float Accessories**.
2. In VESC Tool, open **VESC Express > WiFi**, set **WiFi Mode** to **Access Point** and press **Write**. The remote can
   also connect over Bluetooth. For this, open **VESC Express > Bluetooth**, set **Bluetooth Mode** to **Enabled** and
   press **Write**.
3. Open Float Accessories in VESC Tool, under **App UI**. In **Settings**, turn on **Pubmote Remote** and press
   **Save Config**.

![WiFi Mode in VESC Tool](images/vesc-express-wifi.webp)

![Bluetooth Mode in VESC Tool](images/vesc-express-bluetooth.webp)

![Pubmote Remote and Save Config in Float Accessories](images/float-accessories-settings.webp)

## Pair the remote

1. On the remote, open **Menu > Boards** and tap **Pair New**.
2. Choose **ESP-NOW**. It is faster than Bluetooth. If you choose **BLE**, tap your board in the list.
3. In Float Accessories, open **Configure** and press **Pair Pubmote**.
4. Compare the code on the remote with the one in VESC Tool. If they are the same, press **Accept**.

![Pairing on the remote](images/remote-pairing.webp)

![Pair Pubmote and the code in Float Accessories](images/float-accessories-pairing.webp)

The remote now shows the battery of the board, and connects by itself the next time. It can store more than one board:
tap one in **Menu > Boards** and then **Connect**.

## Allow the board to use the stick

For Refloat, connect VESC Tool to the VESC, not to the VESC Express. Open **Refloat Cfg > Remote**:

- **Remote Type**: UART
- **Tiltback Angle Limit**: how far the stick can tilt the board. At 0 it does nothing
- **Smoothing Time Constant**: how softly the board follows the stick. Older versions have **Tiltback Speed**, which must
  be more than 0
- **Invert Throttle**: which way the board tilts
- **Input Deadband**: at least 1 %, and far below 100 %
- **Maximum Move Speed**: 0, unless you want to drive the motor with the remote. In older versions this is
  **Throttle Current Maximum**

Then press **Write**.

![The settings for the remote in Refloat](images/refloat-remote.webp)

Hold the board and move the stick before you ride: the board must tilt the way you want, and return when you let go.

## What it is good for

On the main screen, the stick tilts the board. Riders use it for:

- Hills: nose up on the way up, nose down on the way down
- Hard acceleration and braking
- Headwind: nose down, so that you lean less
- Drops, bonks, nose slides, tail drags and climbing over things
- Finding your balance again
- Bucking friends off your board

## If something does not work

### The remote does not connect, or loses the board

- Is the right board selected in **Menu > Boards**?
- For ESP-NOW, **WiFi Mode** of the VESC Express must be **Access Point**. **Station** makes it search other channels.

### The remote shows no pairing code

- The VESC and the VESC Express need firmware 6.05 or newer.
- **Pubmote Remote** must be on in Float Accessories, and saved.
- See if Float Accessories stopped with an error: VESC Tool shows it under **LispBM Scripting**.

### It is connected, but the board does not tilt

- Check the [settings of Refloat](#allow-the-board-to-use-the-stick).
- The VESC and the VESC Express need the same firmware version, and a working CAN connection.

### The board tilts the wrong way

Change **Invert Throttle** in Refloat, or **Menu > Settings > Inputs > Invert stick** on the remote.

### The battery of the board always shows 0 %

Refloat before version 1.1 and all versions of the Float package do not send it. Update to Refloat 1.1 or newer.

### Something else

[Open an issue](https://github.com/techfoundrynz/Pubmote/issues) with your remote, its version from **Menu > About**, and
the step that does not work.
