import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import worker from '../src/index';

const limit = vi.fn(async (_options: { key: string }) => ({ success: true }));
const env = { OTA_RATE_LIMITER: { limit } };
const get = (path: string, method = 'GET') =>
  worker.fetch(new Request('https://api.pubmote.com' + path, { method }), env);

/** The start of what Cloudflare Images gives, up to where the Worker reads it. */
function sheet(width = 1248, height = 1521, kind = 3): Uint8Array {
  const png = Buffer.alloc(100);
  png.writeUInt32BE(width, 16);
  png.writeUInt32BE(height, 20);
  png.set([8, kind], 24);
  return png;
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
  expect(String(fetch.mock.calls[0][0])).toBe(
    'https://codex-pets.net/api/pets?page=2&pageSize=1&sort=popular',
  );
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

test('searches', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  fetch.mockResolvedValueOnce(Response.json({ pets: [{ id: 'cat' }], totalPages: 2 }));
  const response = await get('/pets/catalog?page=1&pageSize=1&q=big%20cat%26page%3D9');
  expect(await response.json()).toMatchObject({ pages: 2, pets: [{ id: 'cat' }] });
  expect(String(fetch.mock.calls[0][0])).toBe(
    'https://codex-pets.net/api/pets?page=1&pageSize=1&sort=popular&q=big+cat%26page%3D9',
  );
  fetch.mockResolvedValueOnce(Response.json({ pets: [], totalPages: 0 }));
  expect((await get('/pets/catalog?pageSize=1&q=xyz')).status).toBe(404);
});

test('makes each size of a pet once', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  // Old and new sheets, for a small and a large screen.
  for (const [frame, height] of [
    [72, 702],
    [156, 1859],
  ]) {
    fetch.mockResolvedValueOnce(
      Response.json({ pet: { spritesheetUrl: '/assets/pets/pingu/sheet.png' } }),
    );
    fetch.mockResolvedValueOnce(picture(sheet(frame * 8, height)));
    for (const query of ['', '?again']) {
      const response = await get(`/pets/${frame}/pingu.png${query}`);
      expect(response.status).toBe(200);
      expect(new Uint8Array(await response.arrayBuffer())).toEqual(
        new Uint8Array(sheet(frame * 8, height)),
      );
    }
    expect(fetch.mock.calls.map(([url]) => String(url))).toEqual([
      'https://codex-pets.net/api/pets/pingu',
      'https://codex-pets.net/assets/pets/pingu/sheet.png',
    ]);
    // Other options would count as another transformation, and a quality of 100 gives no palette.
    const image = { width: frame * 8, format: 'png-force', quality: 99 };
    expect(fetch.mock.calls[1][1]).toMatchObject({ cf: { image } });
    fetch.mockClear();
  }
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
    [picture(sheet(1248, 1521, 6)), 502],
    [picture(sheet(1248, 1520)), 502],
    [picture(sheet().slice(0, 20)), 502],
    [picture(), 200],
  ] as const) {
    const pet = { spritesheetUrl: '/assets/pets/pingu/sheet.png' };
    fetch.mockResolvedValueOnce(Response.json({ pet }));
    fetch.mockResolvedValueOnce(answer);
    expect((await get('/pets/156/pingu.png')).status).toBe(status);
  }
});

test('refuses bad requests and bad sources', async () => {
  const fetch = vi.spyOn(globalThis, 'fetch');
  expect((await get('/pets/catalog?pageSize=1', 'POST')).status).toBe(405);
  for (const path of [
    '/pets/',
    '/pets/unknown',
    '/pets/a.preview',
    '/pets/156/a%2Fb.png',
    '/pets/150/a.png',
    '/pets/204/a.png',
    '/pets/00/a.png',
  ])
    expect((await get(path)).status).toBe(404);
  for (const query of [
    'page=0&pageSize=1',
    'page=1.5&pageSize=1',
    'page=10001&pageSize=1',
    'page=1',
  ])
    expect((await get(`/pets/catalog?${query}`)).status).toBe(400);
  limit.mockResolvedValueOnce({ success: false });
  expect((await get('/pets/156/pingu.png')).status).toBe(429);
  expect(fetch).not.toHaveBeenCalled();
  for (const spritesheetUrl of ['https://example.org/assets/pets/a.png', '/private', 5]) {
    fetch.mockResolvedValueOnce(Response.json({ pet: { spritesheetUrl } }));
    expect((await get('/pets/156/pingu.png')).status).toBe(502);
  }
  expect(fetch).toHaveBeenCalledTimes(3);
  fetch.mockResolvedValueOnce(new Response('Unavailable', { status: 503 }));
  expect((await get('/pets/catalog?pageSize=1')).status).toBe(502);
  fetch.mockResolvedValueOnce(Response.json('x'.repeat(129 * 1024)));
  expect((await get('/pets/catalog?pageSize=1')).status).toBe(502);
});
