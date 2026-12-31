import { afterEach, describe, expect, it, vi } from 'vitest';
import { ReleaseType } from '../src/types';
import {
  availableChips,
  chipLabel,
  choosePackage,
  fetchFloatAccessoriesReleases,
  type FloatAccessoriesRelease,
  sortVersions,
  UNIVERSAL,
} from '../src/utils/floatAccessories';

function release(version: string, chips?: string[]): FloatAccessoriesRelease {
  return {
    version,
    date: '2026-12-29T09:59:22Z',
    releaseType: ReleaseType.Prerelease,
    variants: [{ variant: version, date: '', zipUrl: `https://github.com/${version}` }],
    ...(chips && {
      chips: chips.map((chip) => ({
        chip,
        variant: `${chip}-${version}`,
        zipUrl: `https://github.com/${chip}-${version}`,
      })),
    }),
  };
}

afterEach(() => vi.restoreAllMocks());

describe('Float Accessories versions', () => {
  it('sorts by version number, newest first', () => {
    const versions = sortVersions(
      ['v4.4.1', 'v4.10.0-beta.2', 'v4.10.0', 'v2.5.0', 'v4.10.0-beta.10', 'v4.9.0'].map(
        (version) => release(version),
      ),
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

  it('offers the package of the chosen chip, and the universal one for older versions', () => {
    const current = release('v4.4.1', ['esp32s31', 'esp32s3', 'esp32']);
    expect(choosePackage(current, 'esp32s3')?.variant).toBe('esp32s3-v4.4.1');
    expect(choosePackage(current, 'esp32')?.variant).toBe('esp32-v4.4.1');
    expect(choosePackage(current, UNIVERSAL)).toEqual(current.variants[0]);
    const old = release('v4.1.0');
    expect(choosePackage(old, 'esp32c3')).toEqual(old.variants[0]);
  });

  it('offers nothing for a chip that the version does not run on', () => {
    expect(choosePackage(release('v4.4.1', ['esp32s3']), 'esp32p4')).toBeNull();
    for (const chip of ['esp32', 'esp32s31'])
      expect(choosePackage(release('v4.1.0'), chip)).toBeNull();
  });

  it('needs a choice only if the release has packages for single chips', () => {
    expect(choosePackage(release('v4.4.1', ['esp32s3']), '')).toBeNull();
    expect(choosePackage(release('v4.1.0', []), '')?.variant).toBe('v4.1.0');
    // The answer of an older API
    expect(choosePackage(release('v4.4.1'), '')?.variant).toBe('v4.4.1');
  });

  it('lists the chips of all releases, also ones it does not know', () => {
    const releases = [
      release('v5.0.0', ['esp32s31', 'esp32s3', 'esp32c61']),
      release('v4.4.1', ['esp32s3', 'esp32']),
      release('v4.1.0'),
    ];
    expect(availableChips(releases).map(chipLabel)).toEqual([
      'ESP32',
      'ESP32-C61',
      'ESP32-S3',
      'ESP32-S31',
    ]);
    expect(availableChips([release('v4.4.1')])).toEqual([]);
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
