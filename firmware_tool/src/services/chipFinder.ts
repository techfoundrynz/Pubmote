import { chipOfHardware } from '../utils/vescBoards';
import {
  COMM_FORWARD_CAN,
  COMM_FW_VERSION,
  COMM_LISP_PRINT,
  COMM_LISP_REPL_CMD,
  COMM_PING_CAN,
  encodePacket,
  type FirmwareInfo,
  HW_TYPE_CUSTOM_MODULE,
  PacketReader,
  parseFirmwareInfo,
} from './vescProtocol';

/** A connection that carries VESC packets. */
export interface VescLink {
  write(data: Uint8Array): Promise<void>;
  /** Called with everything that arrives. */
  onData?: (data: Uint8Array) => void;
  close(): Promise<void>;
}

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

type Match<T> = (payload: Uint8Array) => T | null;

const text = new TextEncoder();

/**
 * Asks the connected device, and if that is a motor controller the ones behind it on CAN, for their
 * hardware. It only reads. Only a VESC Express is asked for its chip, never a motor controller.
 */
export async function findExpressBoards(
  link: VescLink,
  signal: AbortSignal,
): Promise<SearchResult> {
  let reader = new PacketReader();
  let listener: ((payload: Uint8Array) => void) | null = null;
  link.onData = (data) => reader.push(data).forEach((payload) => listener?.(payload));

  /** Repeats a request until an answer fits. Null if none does. */
  async function ask<T>(
    request: number[],
    can: number | null,
    match: Match<T>,
    tries: number,
    ms: number,
  ) {
    const packet = Uint8Array.from(can === null ? request : [COMM_FORWARD_CAN, can, ...request]);
    for (let i = 0; i < tries; i++) {
      signal.throwIfAborted();
      // Half a packet from before must not swallow the answer.
      reader = new PacketReader();
      const answer = new Promise<T | null>((resolve) => {
        const timeout = setTimeout(() => resolve(null), ms);
        signal.addEventListener('abort', () => resolve(null), { once: true });
        listener = (payload) => {
          const value = match(payload);
          if (value === null) return;
          clearTimeout(timeout);
          resolve(value);
        };
      });
      await link.write(encodePacket(packet));
      const value = await answer;
      listener = null;
      if (value !== null) return value;
    }
    signal.throwIfAborted();
    return null;
  }

  async function board({ hardware }: FirmwareInfo, can: number | null): Promise<ExpressBoard> {
    // Packages print at any time, so the answer needs a mark. The board drops a second command
    // within 0.5 s. Firmware from before July 2026 has no hw-target and prints an error instead.
    const mark = `pubmote-chip-${can ?? 'direct'}`;
    const command = `(str-merge "${mark} " (sysinfo 'hw-target))`;
    const pattern = new RegExp(`"${mark} (esp32[a-z0-9]*)"`);
    const chip = await ask(
      [COMM_LISP_REPL_CMD, ...text.encode(command), 0],
      can,
      (payload) =>
        payload[0] === COMM_LISP_PRINT
          ? (pattern.exec(new TextDecoder().decode(payload.slice(1)))?.[1] ?? null)
          : null,
      3,
      1500,
    );
    return { hardware, chip: chip ?? chipOfHardware(hardware) };
  }

  // The board can restart when the USB port opens, so this waits for a while.
  const direct = await ask([COMM_FW_VERSION], null, parseFirmwareInfo, 6, 1000);
  if (!direct) return { answered: false, boards: [] };
  if (direct.type === HW_TYPE_CUSTOM_MODULE)
    return { answered: true, boards: [await board(direct, null)] };

  // It tries 255 addresses for 10 ms each before it answers.
  const devices = await ask(
    [COMM_PING_CAN],
    null,
    (payload) => (payload[0] === COMM_PING_CAN ? [...payload.slice(1)] : null),
    2,
    6000,
  );
  const boards: ExpressBoard[] = [];
  const seen = new Set([direct.uuid]);
  for (const can of devices ?? []) {
    // An answer does not say who sent it. A late one is known by its UUID.
    const info = await ask(
      [COMM_FW_VERSION],
      can,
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
