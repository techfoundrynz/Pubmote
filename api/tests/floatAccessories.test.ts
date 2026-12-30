import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import worker from '../src/index';

const url = 'https://api.pubmote.com/float-accessories/v1/releases';
const limit = vi.fn(async (_options: { key: string }) => ({ success: true }));
const env = { RELEASES_AUTH_TOKEN: 'secret', OTA_RATE_LIMITER: { limit } };

function release(tagName: string, names: string[], options = {}) {
  return {
    tagName,
    createdAt: '2026-12-29T09:59:22Z',
    isDraft: false,
    isPrerelease: true,
    assets: { nodes: names.map((name) => ({ name })) },
    ...options,
  };
}
function page(nodes: unknown[], endCursor: string | null = null) {
  return Response.json({
    data: {
      repository: { releases: { pageInfo: { hasNextPage: endCursor !== null, endCursor }, nodes } },
    },
  });
}
async function versions(response: Response) {
  return ((await response.json()) as { version: string }[]).map((r) => r.version);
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
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  limit.mockReset().mockResolvedValue({ success: true });
});

test('lists the packages of each release, with a readable CORS response', async () => {
  vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
    page([
      release('float_accessories-v4.4.1', [
        'float_accessories_esp32-4.4.1.vescpkg',
        'float_accessories_esp32s31-4.4.1.vescpkg',
        'float_accessories-4.4.1.vescpkg',
        // Not packages of this version for one chip.
        'float_accessories_esp32s3-4.4.0.vescpkg',
        'float_accessories_debug-4.4.1.vescpkg',
        'float_accessories_esp32c3-4.4.1.zip',
      ]),
      release('float_accessories-v4.3.0', ['float_accessories-4.3.0.vescpkg'], {
        isPrerelease: false,
      }),
    ]),
  );
  const response = await worker.fetch(new Request(url), env);
  expect(response.status).toBe(200);
  expect(response.headers.get('Access-Control-Allow-Origin')).toBe('*');
  const list = (await response.json()) as { version: string; releaseType: string }[];
  expect(list[0]).toEqual({
    version: 'v4.4.1',
    date: '2026-12-29T09:59:22Z',
    releaseType: 'prerelease',
    variants: [
      {
        variant: 'float_accessories-4.4.1.vescpkg',
        date: '2026-12-29T09:59:22Z',
        zipUrl:
          'https://github.com/techfoundrynz/express_accessories/releases/download/float_accessories-v4.4.1/float_accessories-4.4.1.vescpkg',
      },
    ],
    chips: ['esp32', 'esp32s31'].map((chip) => ({
      chip,
      variant: `float_accessories_${chip}-4.4.1.vescpkg`,
      zipUrl: `https://github.com/techfoundrynz/express_accessories/releases/download/float_accessories-v4.4.1/float_accessories_${chip}-4.4.1.vescpkg`,
    })),
  });
  expect(list[1]).toMatchObject({ version: 'v4.3.0', releaseType: 'release', chips: [] });
});

test('skips other packages, drafts and releases without the universal package', async () => {
  vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
    page([
      release('esp_led_strip-v1.1.0', ['esp_led_strip-1.1.0.vescpkg']),
      release('esp_led_strip_rs-v1.1.0', ['float_accessories-1.1.0.vescpkg']),
      release('float_accessories-v4.6.0', ['float_accessories-4.6.0.vescpkg'], { isDraft: true }),
      release('float_accessories-v4.5.0', ['float_accessories_esp32s3-4.5.0.vescpkg']),
      release('float_accessories-v4.4.2', []),
      release('float_accessories-v4.4.1', ['float_accessories-4.4.1.vescpkg']),
    ]),
  );
  expect(await versions(await worker.fetch(new Request(url), env))).toEqual(['v4.4.1']);
});

test('reads every page of releases once, then serves the cached list', async () => {
  const fetchMock = vi
    .spyOn(globalThis, 'fetch')
    .mockResolvedValueOnce(
      page([release('float_accessories-v4.4.1', ['float_accessories-4.4.1.vescpkg'])], 'next'),
    )
    .mockResolvedValueOnce(
      page([release('float_accessories-v4.3.0', ['float_accessories-4.3.0.vescpkg'])]),
    );
  for (let i = 0; i < 2; i++)
    expect(await versions(await worker.fetch(new Request(url), env))).toEqual(['v4.4.1', 'v4.3.0']);
  expect(fetchMock).toHaveBeenCalledTimes(2);
  expect(JSON.parse(fetchMock.mock.calls[1][1]!.body as string).variables).toEqual({
    after: 'next',
  });
});

test('failures are readable, not cached, and do not reach GitHub when limited', async () => {
  const fetchMock = vi
    .spyOn(globalThis, 'fetch')
    .mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValueOnce(page([]));
  const failed = await worker.fetch(new Request(url), env);
  expect(failed.status).toBe(502);
  expect(failed.headers.get('Access-Control-Allow-Origin')).toBe('*');
  expect((await worker.fetch(new Request(url), env)).status).toBe(200);

  limit.mockResolvedValue({ success: false });
  expect((await worker.fetch(new Request(url), env)).status).toBe(429);
  expect(
    (await worker.fetch(new Request(url), { ...env, RELEASES_AUTH_TOKEN: undefined })).status,
  ).toBe(503);
  expect((await worker.fetch(new Request(url, { method: 'POST' }), env)).status).toBe(405);
  expect(fetchMock).toHaveBeenCalledTimes(2);
});
