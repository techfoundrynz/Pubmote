import { existsSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { type FirmwareVersion, ReleaseType } from '../src/types';
import {
  BUNDLED_VERSIONS,
  fetchFloatAccessoriesReleases,
  mergeVersions,
} from '../src/utils/floatAccessories';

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
  it('has a file for every bundled version', () => {
    for (const { variants } of BUNDLED_VERSIONS)
      expect(existsSync(new URL(`../public${variants[0].zipUrl}`, import.meta.url))).toBe(true);
  });

  it('sorts by version number, newest first, and keeps the bundled versions', () => {
    const versions = mergeVersions(
      ['v4.4.1', 'v4.10.0-beta.2', 'v4.10.0', 'v4.10.0-beta.10', 'v4.9.0'].map(release),
    ).map(({ version }) => version);
    expect(versions).toEqual([
      'v4.10.0',
      'v4.10.0-beta.10',
      'v4.10.0-beta.2',
      'v4.9.0',
      'v4.4.1',
      'v4.1.0',
      'v4.0.0',
      'v3.3.0',
      'v3.2.0',
      'v3.1.2',
      'v2.6.0',
      'v2.5.0',
    ]);
  });

  it('lists a version once, from its release, when it is also bundled', () => {
    const versions = mergeVersions([release('v4.1.0')]);
    expect(versions).toHaveLength(BUNDLED_VERSIONS.length);
    expect(versions[0].variants[0].zipUrl).toBe('https://github.com/v4.1.0');
  });

  it('reads the release service and reports its errors', async () => {
    const fetchMock = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(Response.json([release('v4.4.1')]))
      .mockResolvedValueOnce(new Response('', { status: 502 }));
    expect(await fetchFloatAccessoriesReleases()).toEqual([release('v4.4.1')]);
    expect(String(fetchMock.mock.calls[0][0])).toBe(
      'https://api.pubmote.com/float-accessories/v1/releases',
    );
    await expect(fetchFloatAccessoriesReleases()).rejects.toThrow('HTTP 502');
  });
});
