import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { ESPService } from '../src/services/espService';
import type { FirmwareFiles } from '../src/types';

const mocks = vi.hoisted(() => {
  const transport = {
    disconnect: vi.fn(async () => {}),
    connect: vi.fn(async () => {}),
    write: vi.fn(async () => {}),
  };
  return {
    transport,
    port: { addEventListener: vi.fn(), removeEventListener: vi.fn() },
    loader: {
      transport,
      main: vi.fn(async () => 'ESP32-S3'),
      after: vi.fn(async () => {}),
      readFlash: vi.fn(async () => new Uint8Array(16).fill(0xff)),
      writeFlash: vi.fn<(options: unknown) => Promise<void>>(async () => {}),
      chip: { readMac: vi.fn(async () => '28:84:85:85:c8:1c') },
    },
  };
});

vi.mock('@espressif/esptool-js', () => ({
  Transport: class {
    constructor() {
      return mocks.transport;
    }
  },
  ESPLoader: class {
    constructor() {
      return { ...mocks.loader };
    }
  },
}));
vi.mock('../src/utils/delay', () => ({ delay: async () => {} }));
vi.mock('../src/services/stacktraceService', () => ({
  StacktraceService: class {},
}));

beforeEach(() => {
  vi.clearAllMocks();
  mocks.loader.readFlash.mockResolvedValue(new Uint8Array(16).fill(0xff));
  vi.stubGlobal('navigator', {
    serial: { requestPort: async () => mocks.port },
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function device() {
  const service = new ESPService();
  vi.spyOn(service, 'addSerialMonitor').mockImplementation(() => {});
  vi.spyOn(service, 'getVersionInfo').mockResolvedValue({
    version: '0.9.5',
    variant: 'dev',
    hardware: 'test',
  });
  vi.spyOn(service, 'checkCoredump').mockResolvedValue(false);
  return service;
}

const LITTLEFS_SIZE = 0x200000;
const bytes = (value: number) => new Uint8Array(4).fill(value);

function partitionTable(...entries: [string, number, number, number][]) {
  const table = new Uint8Array(0x1000).fill(0xff);
  const view = new DataView(table.buffer);
  entries.forEach(([label, subtype, address, size], i) => {
    const offset = i * 32;
    table.fill(0, offset, offset + 32);
    view.setUint16(offset, 0x50aa, true);
    table.set([1, subtype], offset + 2);
    view.setUint32(offset + 4, address, true);
    view.setUint32(offset + 8, size, true);
    table.set(new TextEncoder().encode(label), offset + 12);
  });
  return table;
}

const table = partitionTable(
  ['otadata', 0, 0xe000, 0x2000],
  ['littlefs', 0x83, 0xdf0000, LITTLEFS_SIZE],
);

const firmware: FirmwareFiles = {
  bootloader: new File([bytes(1)], 'bootloader.bin'),
  partitionTable: new File([table], 'partitions.bin'),
  application: new File([bytes(2)], 'firmware.bin'),
  elf: null,
};

const games = (size = LITTLEFS_SIZE) => new File([new Uint8Array(size)], 'littlefs.bin');

function written() {
  const [{ fileArray }] = mocks.loader.writeFlash.mock.calls[0] as [
    { fileArray: { data: Uint8Array; address: number }[] },
  ];
  return fileArray;
}

test('a fresh-device install reuses the synchronized bootloader without closing or resetting it', async () => {
  const service = device();
  expect((await service.connect()).hasFirmware).toBe(false);
  await service.flash(firmware, true, vi.fn());

  expect(mocks.loader.main).toHaveBeenCalledTimes(1);
  expect(mocks.transport.disconnect).not.toHaveBeenCalled();
  expect(mocks.loader.writeFlash).toHaveBeenCalledWith(expect.objectContaining({ eraseAll: true }));
  expect(written()).toEqual([
    { data: bytes(1), address: 0 },
    { data: table, address: 0x8000 },
    { data: bytes(2), address: 0x10000 },
    { data: new Uint8Array(0x2000).fill(0xff), address: 0xe000 },
  ]);
  expect(mocks.loader.after).toHaveBeenCalledTimes(1);
  expect(mocks.loader.after.mock.invocationCallOrder[0]).toBeGreaterThan(
    mocks.loader.writeFlash.mock.invocationCallOrder[0],
  );
});

test('a running firmware upgrade still re-enters the bootloader', async () => {
  mocks.loader.readFlash.mockResolvedValue(Uint8Array.from([0xe9, ...new Array(15).fill(0)]));
  const service = device();
  expect((await service.connect()).hasFirmware).toBe(true);
  await service.flash(firmware, false, vi.fn());

  expect(mocks.loader.main).toHaveBeenCalledTimes(2);
  // The library throws when one loader enters the bootloader twice.
  expect(new Set(mocks.loader.main.mock.contexts).size).toBe(2);
  expect(mocks.transport.disconnect).toHaveBeenCalledTimes(2);
  expect(mocks.loader.writeFlash).toHaveBeenCalledTimes(1);
  expect(mocks.loader.writeFlash).toHaveBeenCalledWith(
    expect.objectContaining({ eraseAll: false }),
  );
});

test("console commands cannot corrupt a fresh device's bootloader session", async () => {
  const service = device();
  await service.connect();
  await expect(service.sendCommand('settings')).rejects.toThrow('bootloader mode');
  expect(mocks.transport.write).not.toHaveBeenCalled();
});

test('disconnect clears the ready bootloader state before a later normal connection', async () => {
  const service = device();
  await service.connect();
  await service.disconnect();
  mocks.loader.readFlash.mockResolvedValue(Uint8Array.from([0xe9, ...new Array(15).fill(0)]));
  await service.connect();
  await service.sendCommand('settings');
  expect(mocks.transport.write).toHaveBeenCalledTimes(1);
  await service.flash(firmware, false, vi.fn());
  expect(mocks.loader.main).toHaveBeenCalledTimes(3);
});

test('a failed connection closes the port, so that the next one can open it', async () => {
  mocks.loader.main.mockRejectedValueOnce(new Error('Failed to connect with the device'));
  const service = device();
  await expect(service.connect()).rejects.toThrow('Failed to connect');
  expect(mocks.transport.disconnect).toHaveBeenCalledTimes(1);
});

test('progress follows the size of the files', async () => {
  const service = device();
  await service.connect();
  const onProgress = vi.fn();
  await service.flash({ ...firmware, littlefs: games() }, false, onProgress);
  const [{ reportProgress }] = mocks.loader.writeFlash.mock.calls[0] as [
    { reportProgress(file: number, written: number, total: number): void },
  ];
  reportProgress(3, LITTLEFS_SIZE / 2, LITTLEFS_SIZE);
  expect(onProgress.mock.calls[0][0].status).toBe('Writing LittleFS filesystem...');
  expect(onProgress.mock.calls[0][0].progress).toBeCloseTo(0.5, 2);
});

test('bundled games are always flashed to LittleFS without erasing high scores', async () => {
  const service = device();
  await service.connect();
  await service.flash({ ...firmware, littlefs: games() }, false, vi.fn());
  expect(mocks.loader.writeFlash).toHaveBeenCalledWith(
    expect.objectContaining({ eraseAll: false }),
  );
  expect(written().map(({ address }) => address)).toEqual([0, 0x8000, 0x10000, 0xdf0000, 0xe000]);
});

test('a mismatched filesystem image fails before any erase or write', async () => {
  const service = device();
  await service.connect();
  await expect(service.flash({ ...firmware, littlefs: games(123) }, true, vi.fn())).rejects.toThrow(
    'does not match',
  );
  expect(mocks.loader.writeFlash).not.toHaveBeenCalled();
});

test('filesystem-only installs read the existing partition table', async () => {
  const service = device();
  await service.connect();
  mocks.loader.readFlash.mockResolvedValue(table);
  await service.flash(
    { bootloader: null, partitionTable: null, application: null, elf: null, littlefs: games() },
    false,
    vi.fn(),
  );
  expect(mocks.loader.readFlash).toHaveBeenLastCalledWith(0x8000, 0x1000);
  expect(written().map(({ address }) => address)).toEqual([0xdf0000]);
});

test('missing LittleFS partition fails before erasing the device', async () => {
  const service = device();
  await service.connect();
  await expect(
    service.flash({ ...firmware, partitionTable: null, littlefs: games() }, true, vi.fn()),
  ).rejects.toThrow('No LittleFS partition');
  expect(mocks.loader.writeFlash).not.toHaveBeenCalled();
});
