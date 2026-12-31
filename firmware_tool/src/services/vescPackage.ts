import { crc16 } from './vescProtocol';

// Reads a .vescpkg and prepares it for the flash of a VESC Express, as VESC Tool does.
// Source: unpackVescPackage, qmlUpload and lispUpload in
// https://github.com/vedderb/vesc_tool/blob/master/codeloader.cpp

// The partitions in the firmware (partition_ota_*.csv), and the limit of VESC Tool for the page.
const MAX_LISP = 512 * 1024;
const MAX_QML = 120 * 1024;

export interface PreparedPackage {
  /** Such as `Float Accessories (ESP32-S3)`. */
  name: string;
  version: string;
  chip: string;
  /** With their headers, as they go into the flash. */
  qml: Uint8Array;
  lisp: Uint8Array;
}

/** The file cannot be installed. The message is for the user. */
export class PackageError extends Error {}

type Bytes = Uint8Array<ArrayBuffer>;

async function pipe(data: Bytes, stream: GenericTransformStream): Promise<Bytes> {
  return new Uint8Array(
    await new Response(new Blob([data]).stream().pipeThrough(stream)).arrayBuffer(),
  );
}

function concat(...parts: Uint8Array[]): Bytes {
  const result = new Uint8Array(parts.reduce((size, part) => size + part.length, 0));
  let at = 0;
  for (const part of parts) {
    result.set(part, at);
    at += part.length;
  }
  return result;
}

const uint32 = (value: number) =>
  Uint8Array.of(value >>> 24, (value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff);

/** Adds the size and the checksum. The data starts with two bytes of flags, which only the CRC covers. */
function withHeader(data: Uint8Array): Uint8Array {
  const crc = crc16(data);
  return concat(uint32(data.length - 2), Uint8Array.of(crc >> 8, crc & 0xff), data);
}

class Fields {
  private at = 0;
  constructor(private data: Bytes) {}

  get done() {
    return this.at >= this.data.length;
  }
  string(): string {
    const end = this.data.indexOf(0, this.at);
    if (end < 0) throw new Error('Text without an end');
    const value = new TextDecoder().decode(this.data.subarray(this.at, end));
    this.at = end + 1;
    return value;
  }
  number(bytes: 2 | 4): number {
    let value = 0;
    for (const byte of this.bytes(bytes)) value = value * 256 + byte;
    return value;
  }
  bytes(length: number): Bytes {
    if (this.at + length > this.data.length) throw new Error('Ends too early');
    this.at += length;
    return this.data.subarray(this.at - length, this.at);
  }
}

/** The chips that have native libraries in the package. Their names end in `-esp32s3`. */
function chipsOf(lisp: Bytes): string[] {
  const fields = new Fields(lisp.subarray(2));
  fields.string();
  const chips = new Set<string>();
  for (let count = fields.number(2); count > 0; count--) {
    const chip = /-(esp32[a-z0-9]*)$/.exec(fields.string())?.[1];
    fields.bytes(8);
    if (chip) chips.add(chip);
  }
  return [...chips];
}

export async function preparePackage(file: Bytes): Promise<PreparedPackage> {
  const parts: Record<string, Bytes> = {};
  let chips: string[];
  try {
    // Qt puts the size before the data. The end has a checksum, so a damaged file fails here.
    const fields = new Fields(await pipe(file.subarray(4), new DecompressionStream('deflate')));
    if (fields.string() !== 'VESC Packet') throw new Error('Not a package');
    while (!fields.done) parts[fields.string()] = fields.bytes(fields.number(4));
    chips = chipsOf(parts.lispData);
  } catch {
    throw new PackageError('This file is damaged or not a package.');
  }
  const decode = (data = new Uint8Array()) => new TextDecoder().decode(data);
  const name = decode(parts.name);
  if (!name.startsWith('Float Accessories') || !parts.qmlFile)
    throw new PackageError('This file is not Float Accessories.');
  if (chips.length !== 1)
    throw new PackageError('Only packages for a single chip can be installed here.');

  const script = concat(
    new TextEncoder().encode('import Vedder.vesc.vescinterface 1.0;import "qrc:/mobile";'),
    parts.qmlFile,
  );
  const compressed = await pipe(script, new CompressionStream('deflate'));
  const fullscreen = parts.qmlIsFullscreen?.[0] === 1;
  const qml = withHeader(
    concat(Uint8Array.of(0, fullscreen ? 2 : 1), uint32(script.length), compressed),
  );
  const lisp = withHeader(parts.lispData);
  if (lisp.length > MAX_LISP || qml.length > MAX_QML)
    throw new PackageError('This package is too large for a VESC Express.');
  const version =
    /Version:? (\d+\.\d+\.\d+)/.exec(decode(parts.description_md ?? parts.description)) ??
    /installedVersion: "(\d+\.\d+\.\d+)"/.exec(decode(parts.qmlFile));
  return { name, version: version?.[1] ?? '', chip: chips[0], qml, lisp };
}
