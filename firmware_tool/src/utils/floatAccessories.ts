import { type FirmwareVersion, ReleaseType } from '../types';
import { otaUrl } from './ota';

export const FLOAT_ACCESSORIES_RELEASES_URL =
  'https://github.com/techfoundrynz/express_accessories/releases?q=float_accessories-v';

function bundled(
  version: string,
  date: string,
  releaseType: ReleaseType,
  file = `float_accessories-${version}.vescpkg`,
): FirmwareVersion {
  return {
    version: `v${version}`,
    date,
    releaseType,
    variants: [{ zipUrl: `/float_accessories/${file}`, date, variant: file }],
  };
}

// Versions from before the GitHub releases, served from public/float_accessories.
// Newer versions are not added here: they come from the releases.
export const BUNDLED_VERSIONS: FirmwareVersion[] = [
  bundled('2.5.0', '2/6/2025', ReleaseType.Release),
  bundled('2.6.0', '3/28/2025', ReleaseType.Release),
  bundled('3.1.2', '7/24/2025', ReleaseType.Release, 'float_accessories_3.1.2.vescpkg'),
  bundled('3.2.0', '7/29/2025', ReleaseType.Release),
  bundled('3.3.0', '7/5/2026', ReleaseType.Release),
  bundled('4.0.0', '8/16/2026', ReleaseType.Nightly),
  bundled('4.1.0', '10/11/2026', ReleaseType.Nightly),
];

// A suffixed version (4.5.0-beta.1) comes before the plain one.
function compareVersions(a: string, b: string): number {
  const [coreA, coreB] = [a, b].map((version) => version.split('-')[0]);
  return (
    coreA.localeCompare(coreB, 'en', { numeric: true }) ||
    Number(a === coreA) - Number(b === coreB) ||
    a.localeCompare(b, 'en', { numeric: true })
  );
}

/** Bundled and released versions, newest first. A release replaces a bundled copy. */
export function mergeVersions(released: FirmwareVersion[]): FirmwareVersion[] {
  const byVersion = new Map(
    [...BUNDLED_VERSIONS, ...released].map((version) => [version.version, version]),
  );
  return [...byVersion.values()].sort((a, b) => compareVersions(b.version, a.version));
}

export async function fetchFloatAccessoriesReleases(
  signal?: AbortSignal,
): Promise<FirmwareVersion[]> {
  const response = await fetch(otaUrl('/float-accessories/v1/releases'), {
    signal,
    cache: 'no-store',
  });
  if (!response.ok) throw new Error(`Failed to fetch releases: HTTP ${response.status}`);
  return response.json();
}
