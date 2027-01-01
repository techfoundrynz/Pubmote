import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { findExpressBoards } from '../src/services/chipFinder';
import type { VescLink } from '../src/services/vescClient';
import { crc16, encodePacket, PacketReader, parseFirmwareInfo } from '../src/services/vescProtocol';

const text = new TextEncoder();
const bytes = (value: string) => Uint8Array.from(Buffer.from(value.replace(/\s/g, ''), 'hex'));

interface Device {
  hardware: string;
  uuid: number;
  /** 0 for a motor controller, 1 for a BMS, 2 for a VESC Express. */
  type: number;
  /** The answer to `(sysinfo 'hw-target)`. Without it, the firmware prints an error. */
  target?: string;
  can?: Record<number, Device>;
}

const firmwareInfo = ({ hardware, uuid, type }: Device) =>
  // As in commands.c: version, name, UUID, not paired, no test version, type, and more fields.
  Uint8Array.from([
    ...[0, 7, 0, ...text.encode(hardware), 0, ...Array(12).fill(uuid)],
    ...[0, 0, type, 1, 0, 0, 0, 0, 0, 1, 2, 3, 4],
  ]);

/** A device that answers like the firmware does, in pieces of 20 bytes. */
function connect(root: Device, options: { ignore?: (request: string) => boolean } = {}) {
  const requests: { device: Device; payload: Uint8Array }[] = [];
  const reader = new PacketReader();
  const send = (payload: Uint8Array) => {
    const packet = encodePacket(payload);
    for (let at = 0; at < packet.length; at += 20) link.onData?.(packet.slice(at, at + 20));
  };
  const process = (device: Device, payload: Uint8Array) => {
    requests.push({ device, payload });
    const [command] = payload;
    const lisp = new TextDecoder().decode(payload.slice(1, -1));
    if (options.ignore?.(command === 138 ? lisp : String(command))) return;
    if (command === 0) send(firmwareInfo(device));
    if (command === 62) send(Uint8Array.from([62, ...Object.keys(device.can ?? {}).map(Number)]));
    if (command === 34 && device.can?.[payload[1]])
      process(device.can[payload[1]], payload.slice(2));
    if (command === 138) {
      const mark = /"(.*) "/.exec(lisp)![1];
      send(Uint8Array.from([135, ...text.encode('BMS: "esp32c6"')]));
      const answer = device.target ? `> "${mark} ${device.target}"` : '***   Error: eval_error';
      send(Uint8Array.from([135, ...text.encode(answer)]));
    }
  };
  const link: VescLink = {
    write: async (data) => reader.push(data).forEach((payload) => process(root, payload)),
    close: async () => {},
  };
  return { link, requests };
}

const RESCUE: Device = { hardware: 'rESCue S3', uuid: 1, type: 2, target: 'esp32s3' };
const MOTOR: Device = { hardware: '60', uuid: 9, type: 0, target: 'esp32c3' };

async function search(link: VescLink, signal = new AbortController().signal) {
  const result = findExpressBoards(link, signal);
  result.catch(() => {});
  await vi.runAllTimersAsync();
  return result;
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('VESC packets', () => {
  it('has the CRC and frames of the firmware', () => {
    expect(crc16(text.encode('123456789'))).toBe(0x31c3);
    expect(encodePacket(Uint8Array.of(0))).toEqual(bytes('02 01 00 0000 03'));
    const long = encodePacket(new Uint8Array(300).fill(7));
    expect([...long.slice(0, 3)]).toEqual([3, 1, 44]);
    expect(new PacketReader().push(long)[0]).toHaveLength(300);
  });

  it('finds packets between noise, broken packets and in single bytes', () => {
    const broken = encodePacket(Uint8Array.of(9, 9, 9));
    broken[3] ^= 1;
    const stream = [...text.encode('boot\r\n'), ...broken, ...encodePacket(Uint8Array.of(5, 6))];
    const reader = new PacketReader();
    const packets = stream.flatMap((byte) => reader.push(Uint8Array.of(byte)));
    expect(packets).toEqual([Uint8Array.of(5, 6)]);
  });

  it('reads the firmware version, also without the type', () => {
    expect(parseFirmwareInfo(firmwareInfo(RESCUE))).toEqual({
      major: 7,
      minor: 0,
      hardware: 'rESCue S3',
      uuid: '01'.repeat(12),
      type: 2,
    });
    expect(parseFirmwareInfo(Uint8Array.of(0, 3, 40, 52, 0))?.type).toBeNull();
    expect(parseFirmwareInfo(Uint8Array.of(0, 7, 0))).toBeNull();
  });
});

describe('chip of the VESC Express', () => {
  it('asks a connected VESC Express, and ignores what else it prints', async () => {
    const { link } = connect(RESCUE);
    expect(await search(link)).toEqual({
      answered: true,
      boards: [{ hardware: 'rESCue S3', chip: 'esp32s3' }],
    });
  });

  it('uses the name of the hardware if the firmware does not know hw-target', async () => {
    const old = connect({ hardware: 'VESC Express T', uuid: 1, type: 2 });
    expect((await search(old.link)).boards[0].chip).toBe('esp32c3');
    const own = connect({ hardware: 'My Express', uuid: 1, type: 2 });
    expect((await search(own.link)).boards).toEqual([{ hardware: 'My Express', chip: null }]);
  });

  it('trusts the chip more than the name', async () => {
    const { link } = connect({ hardware: 'VESC Express T', uuid: 1, type: 2, target: 'esp32s31' });
    expect((await search(link)).boards[0].chip).toBe('esp32s31');
  });

  it('finds a VESC Express behind a motor controller, and never asks others for their chip', async () => {
    const bms: Device = { hardware: 'BMS', uuid: 3, type: 1, target: 'esp32c6' };
    const { link, requests } = connect({ ...MOTOR, can: { 2: RESCUE, 10: bms, 11: MOTOR } });
    expect(await search(link)).toEqual({
      answered: true,
      boards: [{ hardware: 'rESCue S3', chip: 'esp32s3' }],
    });
    const asked = requests.filter(({ payload }) => payload[0] === 138);
    expect(asked.map(({ device }) => device.hardware)).toEqual(['rESCue S3']);
  });

  it('reports every VESC Express on CAN, or none', async () => {
    const other: Device = { hardware: 'VBMS32', uuid: 4, type: 2, target: 'esp32c3' };
    const two = connect({ ...MOTOR, can: { 2: RESCUE, 3: other } });
    expect((await search(two.link)).boards.map(({ chip }) => chip)).toEqual(['esp32s3', 'esp32c3']);
    expect(await search(connect(MOTOR).link)).toEqual({ answered: true, boards: [] });
  });

  it('only sends commands that read', async () => {
    const { link, requests } = connect({ ...MOTOR, can: { 2: RESCUE } });
    await search(link);
    expect(new Set(requests.map(({ payload }) => payload[0]))).toEqual(new Set([0, 62, 34, 138]));
  });

  it('asks again if the board restarts or drops a command', async () => {
    const counts: Record<string, number> = {};
    const { link } = connect(RESCUE, {
      ignore: (request) => (counts[request] = (counts[request] ?? 0) + 1) < 3,
    });
    expect((await search(link)).boards[0].chip).toBe('esp32s3');
  });

  it('is not blocked by bytes that look like the start of a long packet', async () => {
    const { link } = connect(RESCUE);
    const { write } = link;
    let first = true;
    link.write = async (data) => {
      if (first) link.onData?.(Uint8Array.of(3, 1, 3));
      first = false;
      await write(data);
    };
    expect((await search(link)).boards[0].chip).toBe('esp32s3');
  });

  it('ends without an answer, or when it is cancelled', async () => {
    const silent: VescLink = { write: async () => {}, close: async () => {} };
    expect(await search(silent)).toEqual({ answered: false, boards: [] });
    const controller = new AbortController();
    const result = findExpressBoards(silent, controller.signal);
    controller.abort();
    await expect(result).rejects.toThrow();
  });
});
