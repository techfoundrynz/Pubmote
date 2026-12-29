import { afterEach, describe, expect, it, vi } from 'vitest';
import { type FirmwareVersion, ReleaseType } from '../src/types';
import { fetchFloatAccessoriesReleases, sortVersions } from '../src/utils/floatAccessories';

function release(version: string): FirmwareVersion {
  return {
    version,
    date: '2026-12-29T09:59:22Z',
    releaseType: ReleaseType.Prerelease,
    variants: [{ variant: version, date: '', zipUrl: `https://github.com/${version}` }],
  };
}

afterEach(() => vi.restoreAllMocks());

describe('Float Accessories versions', () => {
  it('sorts by version number, newest first', () => {
    const versions = sortVersions(
      ['v4.4.1', 'v4.10.0-beta.2', 'v4.10.0', 'v2.5.0', 'v4.10.0-beta.10', 'v4.9.0'].map(release),
    ).map(({ version }) => version);
    expect(versions).toEqual([
      'v4.10.0',
      'v4.10.0-beta.10',
      'v4.10.0-beta.2',
      'v4.9.0',
      'v4.4.1',
      'v2.5.0',
    ]);
  });

  it('reads the release service and reports its errors', async () => {
    const fetchMock = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(Response.json([release('v2.5.0'), release('v4.4.1')]))
      .mockResolvedValueOnce(new Response('', { status: 502 }));
    expect(await fetchFloatAccessoriesReleases()).toEqual([release('v4.4.1'), release('v2.5.0')]);
    expect(String(fetchMock.mock.calls[0][0])).toBe(
      'https://api.pubmote.com/float-accessories/v1/releases',
    );
    await expect(fetchFloatAccessoriesReleases()).rejects.toThrow('HTTP 502');
  });
});
