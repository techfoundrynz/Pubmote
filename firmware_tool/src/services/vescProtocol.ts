// The packets of VESC devices, which are the same over Bluetooth and USB.
// Source: packet.c and commands.c in https://github.com/vedderb/vesc_express

export const COMM_FW_VERSION = 0;
export const COMM_FORWARD_CAN = 34;
export const COMM_PING_CAN = 62;
export const COMM_GET_QML_UI_APP = 118;
export const COMM_QMLUI_ERASE = 120;
export const COMM_QMLUI_WRITE = 121;
export const COMM_LISP_READ_CODE = 130;
export const COMM_LISP_WRITE_CODE = 131;
export const COMM_LISP_ERASE_CODE = 132;
export const COMM_LISP_SET_RUNNING = 133;
export const COMM_LISP_PRINT = 135;
export const COMM_LISP_REPL_CMD = 138;

/** Set by a VESC Express. A motor controller has 0 and a BMS 1. */
export const HW_TYPE_CUSTOM_MODULE = 2;

const MAX_PAYLOAD = 512;

export function crc16(data: Uint8Array): number {
  let crc = 0;
  for (const byte of data) {
    crc ^= byte << 8;
    for (let bit = 0; bit < 8; bit++)
      crc = crc & 0x8000 ? ((crc << 1) ^ 0x1021) & 0xffff : crc << 1;
  }
  return crc;
}

export function encodePacket(payload: Uint8Array): Uint8Array {
  const { length } = payload;
  const crc = crc16(payload);
  const start = length > 255 ? [3, length >> 8, length & 0xff] : [2, length];
  return Uint8Array.from([...start, ...payload, crc >> 8, crc & 0xff, 3]);
}

/** Finds the packets in a stream that can start or break anywhere. */
export class PacketReader {
  private buffer: number[] = [];

  push(data: Uint8Array): Uint8Array[] {
    this.buffer.push(...data);
    const packets: Uint8Array[] = [];
    while (this.buffer.length > 0) {
      const start = this.buffer[0];
      if (start === 2 || start === 3) {
        if (this.buffer.length < start) break;
        const length = start === 2 ? this.buffer[1] : (this.buffer[1] << 8) | this.buffer[2];
        if (length >= (start === 2 ? 1 : 255) && length <= MAX_PAYLOAD) {
          const end = start + length;
          if (this.buffer.length < end + 3) break;
          const payload = Uint8Array.from(this.buffer.slice(start, end));
          const crc = (this.buffer[end] << 8) | this.buffer[end + 1];
          if (this.buffer[end + 2] === 3 && crc === crc16(payload)) {
            packets.push(payload);
            this.buffer.splice(0, end + 3);
            continue;
          }
        }
      }
      this.buffer.shift();
    }
    return packets;
  }
}

export interface FirmwareInfo {
  major: number;
  minor: number;
  hardware: string;
  uuid: string;
  /** Null in very old firmware, which only motor controllers have. */
  type: number | null;
}

export function parseFirmwareInfo(payload: Uint8Array): FirmwareInfo | null {
  const nameEnd = payload.indexOf(0, 3);
  if (payload[0] !== COMM_FW_VERSION || nameEnd < 0) return null;
  // Then 12 bytes of UUID, if it is paired, the test version and the type.
  const uuid = payload.slice(nameEnd + 1, nameEnd + 13);
  return {
    major: payload[1],
    minor: payload[2],
    hardware: new TextDecoder().decode(payload.slice(3, nameEnd)),
    uuid: [...uuid].map((byte) => byte.toString(16).padStart(2, '0')).join(''),
    type: payload[nameEnd + 15] ?? null,
  };
}
