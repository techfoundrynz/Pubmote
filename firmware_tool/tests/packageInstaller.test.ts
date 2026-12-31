import { deflateSync, inflateSync } from 'node:zlib';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { checkTarget, installPackage } from '../src/services/packageInstaller';
import { VescClient, type VescLink } from '../src/services/vescClient';
import { type PreparedPackage, preparePackage } from '../src/services/vescPackage';
import { crc16, encodePacket, PacketReader } from '../src/services/vescProtocol';

const text = new TextEncoder();
const int32 = (value: number) => {
  const bytes = Buffer.alloc(4);
  bytes.writeInt32BE(value);
  return bytes;
};

/** A .vescpkg like the ones of VESC Tool. */
function vescpkg({
  name = 'Float Accessories (ESP32-S3)',
  imports = ['src/lib-esp32s3', 'version-gen'],
  codeSize = 2000,
  qml = 'Item { property string installedVersion: "4.5.1" }',
} = {}) {
  // Two bytes of flags, the code, and the imports with offset and size
  const lisp = Buffer.concat([
    Buffer.from([0, 0]),
    Buffer.alloc(codeSize, '(print 1)'),
    Buffer.from([0, 0, imports.length]),
    ...imports.flatMap((tag) => [Buffer.from(`${tag}\0`), int32(0), int32(0)]),
  ]);
  const fields = Object.entries({
    name: Buffer.from(name),
    description_md: Buffer.from('Lights'),
    lispData: lisp,
    qmlFile: Buffer.from(qml),
    qmlIsFullscreen: Buffer.from([0]),
  }).flatMap(([key, data]) => [Buffer.from(`${key}\0`), int32(data.length), data]);
  const content = Buffer.concat([Buffer.from('VESC Packet\0'), ...fields]);
  return { file: new Uint8Array([...int32(content.length), ...deflateSync(content)]), lisp, qml };
}

type Partition = 'qml' | 'lisp';

/** A VESC Express with its flash, as in commands.c, flash_helper.c and packet.c of the firmware. */
class Board {
  hardware = 'rESCue S3';
  uuid = 1;
  /** 0 for a motor controller, 1 for a BMS, 2 for a VESC Express. */
  type = 2;
  target: string | null = 'esp32s3';
  /** What one Bluetooth write can carry. The rest of a longer one is cut off. */
  mtu = 244;
  flash = {
    qml: new Uint8Array(128 * 1024).fill(1),
    lisp: new Uint8Array(512 * 1024).fill(1),
  };
  running = true;
  commands: number[] = [];
  writes: number[] = [];
  /** Changes or drops a request, or its answer. */
  onRequest: (payload: Uint8Array) => 'ignore' | 'mute' | 'refuse' | void = () => {};
  connected = true;
  private reader = new PacketReader();

  link: VescLink = {
    chunkSize: 20,
    write: async (data) => {
      const size = this.link.chunkSize ?? data.length;
      for (let at = 0; at < data.length; at += size) {
        if (!this.connected) throw new DOMException('Not connected', 'NetworkError');
        this.writes.push(Math.min(size, data.length - at));
        const part = data.slice(at, at + Math.min(size, this.mtu));
        this.reader.push(part).forEach((payload) => this.process(payload));
      }
    },
    close: async () => {},
  };

  private send(...payload: number[]) {
    this.link.onData?.(encodePacket(Uint8Array.from(payload)));
  }

  /** The size, or 0 if the checksum is wrong. */
  size(partition: Partition) {
    const flash = Buffer.from(this.flash[partition].buffer);
    const size = flash.readUInt32BE(0);
    return size <= flash.length - 8 && crc16(flash.subarray(6, 8 + size)) === flash.readUInt16BE(4)
      ? size
      : 0;
  }

  private process(payload: Uint8Array) {
    const [command, ...data] = payload;
    this.commands.push(command);
    const fault = this.onRequest(payload);
    if (fault === 'ignore') return;
    const reply = (...answer: number[]) => fault !== 'mute' && this.send(command, ...answer);
    const partition = [118, 120, 121].includes(command) ? 'qml' : 'lisp';
    const flash = this.flash[partition];
    const offset = Buffer.from(data.slice(0, 4));
    switch (command) {
      case 0:
        reply(
          ...[7, 0, ...text.encode(this.hardware), 0, ...Array(12).fill(this.uuid)],
          ...[0, 0, this.type, 1, 0, 0, 0, 0, 0],
        );
        break;
      case 138: {
        const mark = /"(.*) "/.exec(new TextDecoder().decode(payload))![1];
        const answer = this.target ? `> "${mark} ${this.target}"` : '*** Error: eval_error';
        this.send(135, ...text.encode(answer));
        break;
      }
      case 120:
      case 132:
        if (command === 132) this.running = false;
        flash.fill(0xff);
        reply(1);
        break;
      case 121:
      case 131:
        if (fault !== 'refuse') flash.set(data.slice(4), offset.readUInt32BE());
        reply(fault === 'refuse' ? 0 : 1, ...offset);
        break;
      case 118:
      case 130: {
        const size = this.size(partition);
        if (size) reply(...int32(size), ...offset.fill(0), ...flash.slice(8, 18));
        else reply(...int32(0), ...int32(0));
        break;
      }
      case 133:
        this.running = data[0] === 1 && this.size('lisp') > 0;
        reply(1);
        break;
    }
  }
}

let board: Board;
let pkg: PreparedPackage;
let progress: [number, number][];

async function settle<T>(task: Promise<T>): Promise<T> {
  task.catch(() => {});
  await vi.runAllTimersAsync();
  return task;
}

async function install() {
  const client = new VescClient(board.link, new AbortController().signal);
  const target = await checkTarget(client, pkg.chip);
  return installPackage(client, target, pkg, (...at) => progress.push(at));
}

const CHANGES = [120, 121, 131, 132, 133];
const changes = () => board.commands.filter((command) => CHANGES.includes(command));

beforeEach(async () => {
  board = new Board();
  progress = [];
  pkg = await preparePackage(vescpkg().file);
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

describe('preparePackage', () => {
  it('makes the data that VESC Tool writes', async () => {
    const { file, lisp, qml } = vescpkg();
    const prepared = await preparePackage(file);
    expect(prepared).toMatchObject({
      name: 'Float Accessories (ESP32-S3)',
      version: '4.5.1',
      chip: 'esp32s3',
    });
    const check = (data: Uint8Array) => {
      const buffer = Buffer.from(data);
      expect(buffer.readUInt32BE(0)).toBe(data.length - 8);
      expect(buffer.readUInt16BE(4)).toBe(crc16(data.subarray(6)));
      return buffer.subarray(6);
    };
    expect(check(prepared.lisp)).toEqual(lisp);
    const page = check(prepared.qml);
    const script = `import Vedder.vesc.vescinterface 1.0;import "qrc:/mobile";${qml}`;
    expect(page.readUInt16BE(0)).toBe(1);
    expect(page.readUInt32BE(2)).toBe(script.length);
    expect(inflateSync(page.subarray(6)).toString()).toBe(script);
  });

  it.each([
    ['another package', vescpkg({ name: 'Refloat' }).file, 'not Float Accessories'],
    ['the universal one', vescpkg({ imports: ['a-esp32c3', 'a-esp32s3'] }).file, 'single chip'],
    ['one without a chip', vescpkg({ imports: [] }).file, 'single chip'],
    ['one that is too large', vescpkg({ codeSize: 512 * 1024 }).file, 'too large'],
    ['a damaged file', vescpkg().file.slice(0, -9), 'damaged'],
    ['any other file', new Uint8Array(100), 'damaged'],
  ])('refuses %s', async (_, file, message) => {
    await expect(preparePackage(file)).rejects.toThrow(message);
  });
});

describe('checkTarget', () => {
  it.each<[string, Partial<Board>, string]>([
    ['a motor controller', { type: 0, hardware: '60' }, 'not a VESC Express'],
    ['a BMS', { type: 1, hardware: 'BMS' }, 'not a VESC Express'],
    ['battery hardware with an ESP32', { hardware: 'VBMS32' }, 'battery system'],
    ['another chip', { target: 'esp32c3' }, 'for the ESP32-S3, but this VESC Express has an'],
    ['old firmware, even with a known name', { target: null }, 'too old'],
    ['a device that does not answer', { onRequest: () => 'ignore' }, 'did not answer'],
  ])('refuses %s and changes nothing', async (_, change, message) => {
    Object.assign(board, change);
    await expect(settle(install())).rejects.toThrow(message);
    expect(changes()).toEqual([]);
    expect(board.running).toBe(true);
  });
});

describe('installPackage', () => {
  const isInstalled = () => {
    expect(board.flash.qml.slice(0, pkg.qml.length)).toEqual(pkg.qml);
    expect(board.flash.lisp.slice(0, pkg.lisp.length)).toEqual(pkg.lisp);
    expect(board.running).toBe(true);
  };

  it('writes, checks and starts the package, and never uses CAN', async () => {
    expect(await settle(install())).toBe(true);
    isInstalled();
    // The rest of the partitions is erased.
    expect(board.flash.lisp[pkg.lisp.length]).toBe(0xff);
    const order = board.commands.filter((command, index, all) => command !== all[index - 1]);
    expect(order).toEqual([0, 138, 0, 120, 121, 118, 132, 131, 130, 133]);
    const total = pkg.qml.length + pkg.lisp.length;
    expect(progress[0]).toEqual([0, total]);
    expect(progress.at(-1)).toEqual([total, total]);
  });

  it.each([
    [512, 244],
    [185, 182],
    [20, 20],
  ])('finds the size of a write for a connection with %i bytes', async (mtu, size) => {
    board.mtu = mtu;
    expect(await settle(install())).toBe(true);
    expect(board.link.chunkSize).toBe(size);
    isInstalled();
  });

  it('uses the safe size if the system refuses larger writes', async () => {
    const { write } = board.link;
    board.link.write = async (data) => {
      if (board.link.chunkSize! > 20) throw new DOMException('Too long', 'NotSupportedError');
      return write(data);
    };
    expect(await settle(install())).toBe(true);
    isInstalled();
  });

  it('repeats what was lost or refused', async () => {
    let count = 0;
    board.onRequest = ([command]) => {
      if (!CHANGES.includes(command) || command === 133) return;
      return (['ignore', undefined, 'mute', undefined, 'refuse', undefined] as const)[count++ % 6];
    };
    expect(await settle(install())).toBe(true);
    isInstalled();
  });

  it('stops if the board does not accept the data, and does not start it', async () => {
    board.onRequest = ([command]) => (command === 131 ? 'refuse' : undefined);
    await expect(settle(install())).rejects.toThrow('did not accept');
    expect(board.commands.filter((command) => command === 131)).toHaveLength(5);
    expect(board.commands).not.toContain(133);
  });

  it('does not start a package that is damaged in the flash', async () => {
    board.onRequest = ([command]) => {
      if (command === 130) board.flash.lisp[500] = 0;
    };
    await expect(settle(install())).rejects.toThrow('check after writing');
    expect(board.commands).not.toContain(133);
  });

  it('leaves nothing that runs if the connection breaks, and a new try repairs it', async () => {
    board.onRequest = ([command]) => {
      if (command === 131 && progress.length > 5) board.connected = false;
    };
    await expect(settle(install())).rejects.toThrow('Not connected');
    expect(progress.length).toBeGreaterThan(0);
    expect(board.size('lisp')).toBe(0);

    board.connected = true;
    board.onRequest = () => {};
    board.link.chunkSize = 20;
    expect(await settle(install())).toBe(true);
    isInstalled();
  });

  it('changes nothing if another board answers after the question', async () => {
    const client = new VescClient(board.link, new AbortController().signal);
    const target = await settle(checkTarget(client, pkg.chip));
    board.uuid = 2;
    await expect(settle(installPackage(client, target, pkg, () => {}))).rejects.toThrow(
      'did not answer',
    );
    expect(changes()).toEqual([]);
  });

  it('says so if the package does not start', async () => {
    board.onRequest = ([command]) => (command === 133 ? 'ignore' : undefined);
    expect(await settle(install())).toBe(false);
  });
});
