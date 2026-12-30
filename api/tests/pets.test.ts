import { PhotonImage } from '@cf-wasm/photon';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import worker from '../src/index';
import { packPet } from '../src/pets';

const limit = vi.fn(async (_options: { key: string }) => ({ success: true }));
const env = { OTA_RATE_LIMITER: { limit } };
const get = (path: string, method = 'GET') =>
  worker.fetch(new Request('https://api.pubmote.com' + path, { method }), env);

/** A sheet where each frame has its own color. */
function sheet(width: number, height: number): Uint8Array {
  const pixels = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++)
      pixels.set(
        [Math.floor(x / 192) * 20, Math.floor(y / 208) * 20, 123, 127],
        (y * width + x) * 4,
      );
  const image = new PhotonImage(pixels, width, height);
  try {
    return image.get_bytes();
  } finally {
    image.free();
  }
}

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

test.each([1872, 2288])('packs a sheet of %i rows', (height) => {
  const packed = packPet(sheet(1536, height));
  expect(packed.length).toBe(16 + 384 * 468 * 4);
  // The same bytes as PET_HEADER in firmware/crates/core/src/pets.rs.
  const header = [0x50, 0x4d, 0x50, 0x45, 0x54, 0x30, 0x31, 0, 48, 0, 52, 0, 9, 0, 4, 1];
  expect([...packed.slice(0, 16)]).toEqual(header);
  for (let row = 0; row < 9; row++)
    for (let column = 0; column < 8; column++) {
      const offset = 16 + ((row * 52 + 26) * 384 + column * 48 + 24) * 4;
      expect([...packed.slice(offset, offset + 4)]).toEqual([column * 20, row * 20, 123, 127]);
    }
});

test('refuses other sheets', () => {
  expect(() => packPet(sheet(192, 208))).toThrow(/dimensions/);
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
  fetch.mockResolvedValueOnce(new Response(sheet(1536, 1872)));
  for (const path of ['/pets/pingu.pet', '/pets/pingu.pet?again']) {
    const response = await get(path);
    expect(response.status).toBe(200);
    expect((await response.arrayBuffer()).byteLength).toBe(718_864);
  }
  expect(fetch.mock.calls.map(([url]) => String(url))).toEqual([
    'https://codex-pets.net/api/pets/pingu',
    'https://codex-pets.net/assets/pets/pingu/sheet.png',
  ]);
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
  fetch.mockResolvedValueOnce(new Response(new Uint8Array(129 * 1024)));
  expect((await get('/pets/catalog?pageSize=1')).status).toBe(502);
});
