import { deflateSync } from 'node:zlib';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import worker from '../src/index';
import { packPet } from '../src/pets';

const limit = vi.fn(async (_options: { key: string }) => ({ success: true }));
const env = { OTA_RATE_LIMITER: { limit } };
const get = (path: string, method = 'GET') =>
  worker.fetch(new Request('https://api.pubmote.com' + path, { method }), env);

const chunk = (type: string, data: Uint8Array) => {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  // Nobody reads the checksum.
  return Buffer.concat([length, Buffer.from(type), data, Buffer.alloc(4)]);
};
/** What Cloudflare Images gives: each frame has its own color. All filters of PNG are in it. */
function sheet(width = 384, height = 468, kind = 3): Uint8Array {
  const pixel = (x: number, y: number) =>
    x < 0 || y < 0 ? 0 : 8 * Math.floor(y / 52) + Math.floor(x / 48);
  const rows = new Uint8Array(height * (width + 1));
  for (let y = 0; y < height; y++) {
    const filter = (rows[y * (width + 1)] = y % 5);
    for (let x = 0; x < width; x++) {
      const [left, up, corner] = [pixel(x - 1, y), pixel(x, y - 1), pixel(x - 1, y - 1)];
      const nearest = [left, up, corner].sort(
        (a, b) => Math.abs(left + up - corner - a) - Math.abs(left + up - corner - b),
      )[0];
      const guess = [0, left, up, Math.floor((left + up) / 2), nearest][filter];
      rows[y * (width + 1) + 1 + x] = pixel(x, y) - guess;
    }
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width);
  head.writeUInt32BE(height, 4);
  head.set([8, kind], 8);
  const packed = deflateSync(rows);
  return Buffer.concat([
    Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'),
    chunk('IHDR', head),
    chunk(
      'PLTE',
      Uint8Array.from({ length: 88 * 3 }, (_, i) => i % 256),
    ),
    chunk('tRNS', new Uint8Array(60).fill(127)),
    chunk('IDAT', packed.subarray(0, 100)),
    chunk('IDAT', packed.subarray(100)),
    chunk('IEND', new Uint8Array()),
  ]);
}
const picture = (data = sheet()) =>
  new Response(data, { headers: { 'Content-Type': 'image/png' } });

beforeEach(() => {
  const stored = new Map<string, Response>();
  vi.stubGlobal('caches', {
    default: {
      match: async (key: Request) => stored.get(key.url)?.clone(),
      put: async (key: Request, value: Response) => {
        stored.set(key.url, value.clone());
      },
    },
  });
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  limit.mockReset().mockResolvedValue({ success: true });
});

test.each([468, 572])('packs a picture of %i rows', async (height) => {
  const packed = await packPet(sheet(384, height));
  expect(packed.length).toBe(180_752);
  // The same bytes as PET_HEADER in firmware/crates/core/src/pets.rs.
  const header = [0x50, 0x4d, 0x50, 0x45, 0x54, 0x30, 0x32, 0, 48, 0, 52, 0, 9, 0, 0, 1];
  expect([...packed.slice(0, 16)]).toEqual(header);
  const half = (value: number) => Math.round((value * 127) / 255);
  expect([...packed.slice(16 + 20, 16 + 24)]).toEqual([half(15), half(16), half(17), 127]);
  expect([...packed.slice(16 + 280, 16 + 284)]).toEqual([210, 211, 212, 255]);
  for (let y = 0; y < 468; y++)
    for (let x = 0; x < 384; x++)
      if (packed[16 + 1024 + y * 384 + x] !== 8 * Math.floor(y / 52) + Math.floor(x / 48))
        throw new Error(`Wrong pixel at ${x}, ${y}`);
});

test('refuses other pictures', async () => {
  await expect(packPet(sheet(48, 52))).rejects.toThrow(/dimensions/);
  await expect(packPet(sheet(384, 468, 6))).rejects.toThrow(/palette/);
  await expect(packPet(sheet().slice(0, 40))).rejects.toThrow();
  await expect(packPet(new Uint8Array())).rejects.toThrow();
});

test('lists one pet for each page', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  fetch.mockResolvedValueOnce(
    Response.json({ pets: [{ id: 'pingu', displayName: 'Pingü' }], totalPages: 3 }),
  );
  const response = await get('/pets/catalog?page=2&pageSize=1');
  expect(await response.json()).toEqual({
    page: 2,
    pages: 3,
    pets: [{ id: 'pingu', name: 'Pingu' }],
  });
  expect(String(fetch.mock.calls[0][0])).toBe('https://codex-pets.net/api/pets?page=2&pageSize=1');
  expect(limit).toHaveBeenCalledWith({ key: 'pets:local' });
  // A name that the remote cannot show, and an id that it would refuse.
  fetch.mockResolvedValueOnce(
    Response.json({ pets: [{ id: 'cat', displayName: '猫' }], totalPages: 3 }),
  );
  expect(await (await get('/pets/catalog?pageSize=1')).json()).toMatchObject({
    pets: [{ name: 'cat' }],
  });
  fetch.mockResolvedValueOnce(Response.json({ pets: [{ id: '../bad' }], totalPages: 3 }));
  expect(await (await get('/pets/catalog?pageSize=1')).json()).toMatchObject({ pets: [] });
});

test('converts a pet once', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  fetch.mockResolvedValueOnce(
    Response.json({ pet: { spritesheetUrl: '/assets/pets/pingu/sheet.png' } }),
  );
  fetch.mockResolvedValueOnce(picture());
  for (const path of ['/pets/pingu.pet', '/pets/pingu.pet?again']) {
    const response = await get(path);
    expect(response.status).toBe(200);
    expect((await response.arrayBuffer()).byteLength).toBe(180_752);
  }
  expect(fetch.mock.calls.map(([url]) => String(url))).toEqual([
    'https://codex-pets.net/api/pets/pingu',
    'https://codex-pets.net/assets/pets/pingu/sheet.png',
  ]);
  // Another width would count as another transformation, and 100 gives no palette.
  const image = { width: 384, format: 'png-force', quality: 99 };
  expect(fetch.mock.calls[1][1]).toMatchObject({ cf: { image } });
});

test('a failed conversion is not kept', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  const failure = (status: number, reason: string) =>
    new Response('ERROR', { status, headers: { 'Cf-Resized': reason } });
  for (const [answer, status] of [
    [failure(429, 'err=9422'), 503],
    [failure(502, 'err=9523'), 502],
    // Cloudflare ignores the options: the sheet as it is.
    [new Response('RIFF', { headers: { 'Content-Type': 'image/webp' } }), 502],
    [picture(sheet(384, 468, 6)), 502],
    [picture(), 200],
  ] as const) {
    const pet = { spritesheetUrl: '/assets/pets/pingu/sheet.png' };
    fetch.mockResolvedValueOnce(Response.json({ pet }));
    fetch.mockResolvedValueOnce(answer);
    expect((await get('/pets/pingu.pet')).status).toBe(status);
  }
});

test('refuses bad requests and bad sources', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  expect((await get('/pets/catalog?pageSize=1', 'POST')).status).toBe(405);
  for (const path of ['/pets/', '/pets/unknown', '/pets/a.preview', '/pets/a%2Fb.pet'])
    expect((await get(path)).status).toBe(404);
  for (const query of [
    'page=0&pageSize=1',
    'page=1.5&pageSize=1',
    'page=10001&pageSize=1',
    'page=1',
  ])
    expect((await get(`/pets/catalog?${query}`)).status).toBe(400);
  limit.mockResolvedValueOnce({ success: false });
  expect((await get('/pets/pingu.pet')).status).toBe(429);
  expect(fetch).not.toHaveBeenCalled();
  for (const spritesheetUrl of ['https://example.org/assets/pets/a.png', '/private', 5]) {
    fetch.mockResolvedValueOnce(Response.json({ pet: { spritesheetUrl } }));
    expect((await get('/pets/pingu.pet')).status).toBe(502);
  }
  expect(fetch).toHaveBeenCalledTimes(3);
  fetch.mockResolvedValueOnce(new Response('Unavailable', { status: 503 }));
  expect((await get('/pets/catalog?pageSize=1')).status).toBe(502);
  fetch.mockResolvedValueOnce(Response.json('x'.repeat(129 * 1024)));
  expect((await get('/pets/catalog?pageSize=1')).status).toBe(502);
});
