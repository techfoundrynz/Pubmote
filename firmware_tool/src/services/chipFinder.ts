import { chipOfHardware } from '../utils/vescBoards';
import { VescClient, type VescLink } from './vescClient';
import {
  COMM_FORWARD_CAN,
  COMM_FW_VERSION,
  COMM_LISP_PRINT,
  COMM_LISP_REPL_CMD,
  COMM_PING_CAN,
  type FirmwareInfo,
  HW_TYPE_CUSTOM_MODULE,
  parseFirmwareInfo,
} from './vescProtocol';

export interface ExpressBoard {
  /** Name of the hardware, such as `rESCue S3`. */
  hardware: string;
  /** Such as `esp32s3`. Null if the board does not tell. */
  chip: string | null;
}

export interface SearchResult {
  /** False if nothing on this connection speaks the VESC protocol. */
  answered: boolean;
  /** Every VESC Express that was found, on the connection itself or behind it on CAN. */
  boards: ExpressBoard[];
}

const text = new TextEncoder();
const forward = (can: number | null) => (can === null ? [] : [COMM_FORWARD_CAN, can]);

/** Who is at the other end of the connection. */
export function askFirmware(client: VescClient): Promise<FirmwareInfo | null> {
  // The board can restart when the USB port opens, so this waits for a while.
  return client.ask([COMM_FW_VERSION], parseFirmwareInfo, 6, 1000);
}

/**
 * The chip that a VESC Express reports itself. Null in firmware from before July 2026, which has no
 * hw-target and prints an error instead.
 */
export function askChip(client: VescClient, can: number | null = null): Promise<string | null> {
  // Packages print at any time, so the answer needs a mark. The board drops a second command within
  // 0.5 s.
  const mark = `pubmote-chip-${can ?? 'direct'}`;
  const command = `(str-merge "${mark} " (sysinfo 'hw-target))`;
  const pattern = new RegExp(`"${mark} (esp32[a-z0-9]*)"`);
  return client.ask(
    [...forward(can), COMM_LISP_REPL_CMD, ...text.encode(command), 0],
    (payload) =>
      payload[0] === COMM_LISP_PRINT
        ? (pattern.exec(new TextDecoder().decode(payload.slice(1)))?.[1] ?? null)
        : null,
    3,
    1500,
  );
}

/**
 * Asks the connected device, and if that is a motor controller the ones behind it on CAN, for their
 * hardware. It only reads. Only a VESC Express is asked for its chip, never a motor controller.
 */
export async function findExpressBoards(
  link: VescLink,
  signal: AbortSignal,
): Promise<SearchResult> {
  const client = new VescClient(link, signal);
  const board = async ({ hardware }: FirmwareInfo, can: number | null) => ({
    hardware,
    chip: (await askChip(client, can)) ?? chipOfHardware(hardware),
  });

  const direct = await askFirmware(client);
  if (!direct) return { answered: false, boards: [] };
  if (direct.type === HW_TYPE_CUSTOM_MODULE)
    return { answered: true, boards: [await board(direct, null)] };

  // It tries 255 addresses for 10 ms each before it answers.
  const devices = await client.ask(
    [COMM_PING_CAN],
    (payload) => (payload[0] === COMM_PING_CAN ? [...payload.slice(1)] : null),
    2,
    6000,
  );
  const boards: ExpressBoard[] = [];
  const seen = new Set([direct.uuid]);
  for (const can of devices ?? []) {
    // An answer does not say who sent it. A late one is known by its UUID.
    const info = await client.ask(
      [...forward(can), COMM_FW_VERSION],
      (payload) => {
        const answer = parseFirmwareInfo(payload);
        return answer && !seen.has(answer.uuid) ? answer : null;
      },
      2,
      1500,
    );
    if (!info) continue;
    seen.add(info.uuid);
    if (info.type === HW_TYPE_CUSTOM_MODULE) boards.push(await board(info, can));
  }
  return { answered: true, boards };
}
