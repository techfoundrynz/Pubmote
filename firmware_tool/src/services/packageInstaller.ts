import { chipLabel } from '../utils/floatAccessories';
import { askChip, askFirmware } from './chipFinder';
import type { VescClient } from './vescClient';
import type { PreparedPackage } from './vescPackage';
import {
  COMM_FW_VERSION,
  COMM_GET_QML_UI_APP,
  COMM_LISP_ERASE_CODE,
  COMM_LISP_READ_CODE,
  COMM_LISP_SET_RUNNING,
  COMM_LISP_WRITE_CODE,
  COMM_QMLUI_ERASE,
  COMM_QMLUI_WRITE,
  HW_TYPE_CUSTOM_MODULE,
  parseFirmwareInfo,
} from './vescProtocol';

// As in VESC Tool
const WRITE_SIZE = 384;

/** Why nothing or not everything was installed. The message is for the user. */
export class InstallError extends Error {}

export interface InstallTarget {
  hardware: string;
  uuid: string;
  chip: string;
}

/**
 * Checks that the package can go on the connected device. Only a VESC Express on this connection
 * itself is accepted. Nothing here ever writes over CAN, so no motor controller can be reached.
 */
export async function checkTarget(client: VescClient, chip: string): Promise<InstallTarget> {
  const info = await askFirmware(client);
  if (!info) throw new InstallError('The device did not answer. Is it a VESC Express?');
  if (info.type !== HW_TYPE_CUSTOM_MODULE)
    throw new InstallError(
      'This is not a VESC Express. Connect to the VESC Express itself, not to the motor controller, or use VESC Tool.',
    );
  // These run the code of the battery in the same place.
  if (/BMS/i.test(info.hardware))
    throw new InstallError(
      `“${info.hardware}” is a battery system. Float Accessories is not installed there.`,
    );
  // Not by the name of the hardware: firmware without this answer cannot run these packages.
  const found = await askChip(client);
  if (!found)
    throw new InstallError(
      'The firmware of this VESC Express is too old. Update it in VESC Tool first.',
    );
  if (found !== chip)
    throw new InstallError(
      `The package is for the ${chipLabel(chip)}, but this VESC Express has an ${chipLabel(found)}.`,
    );
  return { hardware: info.hardware, uuid: info.uuid, chip: found };
}

/**
 * Tries larger Bluetooth writes, as the page cannot ask for the limit of the connection. The request
 * for the version is filled up, as the firmware ignores what follows it.
 */
async function findChunkSize(client: VescClient): Promise<void> {
  const { link } = client;
  if (!link.chunkSize) return;
  const safe = link.chunkSize;
  // Older firmware has a buffer of 255 bytes, and VESC Tool uses at most 244.
  for (const size of [244, 182]) {
    link.chunkSize = size;
    const request = new Uint8Array(size - 5);
    request[0] = COMM_FW_VERSION;
    try {
      if (await client.ask(request, parseFirmwareInfo, 1, 1500)) return;
    } catch {
      // Some systems refuse a write that is too large. A lost connection shows in the next one.
    }
    link.chunkSize = safe;
    // The board may still wait for the rest of a packet that was cut off. Zeros never start one.
    await link.write(new Uint8Array(256));
  }
}

/**
 * Replaces the package on the target. `onProgress` is first called right before the first change. The
 * result is false if everything is written, but the package did not start.
 */
export async function installPackage(
  client: VescClient,
  target: InstallTarget,
  { qml, lisp }: PreparedPackage,
  onProgress: (done: number, total: number) => void,
): Promise<boolean> {
  await findChunkSize(client);
  const info = await askFirmware(client);
  if (info?.uuid !== target.uuid || info.type !== HW_TYPE_CUSTOM_MODULE)
    throw new InstallError('The VESC Express did not answer any more.');

  const total = qml.length + lisp.length;
  let done = 0;
  onProgress(done, total);

  const accepted = (command: number) => (payload: Uint8Array) =>
    payload[0] === command ? payload[1] === 1 : null;

  async function writeChunk(command: number, data: Uint8Array, at: number) {
    const offset = [at >>> 24, (at >> 16) & 0xff, (at >> 8) & 0xff, at & 0xff];
    const request = [command, ...offset, ...data.subarray(at, at + WRITE_SIZE)];
    for (let i = 0; i < 5; i++) {
      const ok = await client.ask(
        request,
        (payload) =>
          payload[0] === command && offset.every((byte, index) => payload[index + 2] === byte)
            ? payload[1] === 1
            : null,
        1,
        2000,
      );
      if (ok) return;
    }
    throw new InstallError('The VESC Express did not accept the data.');
  }

  /**
   * The firmware only tells the size if its own checksum over everything is right. It keeps the result,
   * so nothing may ask for it, or for the firmware version, before everything is written.
   */
  async function isComplete(command: number, data: Uint8Array) {
    const size = await client.ask(
      [command, 0, 0, 0, 10, 0, 0, 0, 0],
      (payload) =>
        payload[0] === command && payload.length >= 9
          ? new DataView(payload.buffer).getUint32(1)
          : null,
      3,
      3000,
    );
    // Without the header and the flags
    return size === data.length - 8;
  }

  async function replace(erase: number, write: number, read: number, data: Uint8Array) {
    const size = data.length + 100;
    const request = [erase, 0, (size >> 16) & 0xff, (size >> 8) & 0xff, size & 0xff];
    // The whole partition, up to 512 KB
    if (!(await client.ask(request, accepted(erase), 2, 15000)))
      throw new InstallError('The VESC Express could not erase the old package.');
    for (let at = 0; at < data.length; at += WRITE_SIZE) {
      await writeChunk(write, data, at);
      done += Math.min(WRITE_SIZE, data.length - at);
      onProgress(done, total);
    }
    if (!(await isComplete(read, data))) throw new InstallError('The check after writing failed.');
  }

  // The order of VESC Tool. Erasing the code stops the old package.
  await replace(COMM_QMLUI_ERASE, COMM_QMLUI_WRITE, COMM_GET_QML_UI_APP, qml);
  await replace(COMM_LISP_ERASE_CODE, COMM_LISP_WRITE_CODE, COMM_LISP_READ_CODE, lisp);
  try {
    const start = [COMM_LISP_SET_RUNNING, 1];
    return !!(await client.ask(start, accepted(COMM_LISP_SET_RUNNING), 1, 8000));
  } catch {
    return false;
  }
}
