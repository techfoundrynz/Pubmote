import type { FirmwareVersion } from '../types';
import { otaUrl } from './ota';

export const FLOAT_ACCESSORIES_RELEASES_URL =
  'https://github.com/techfoundrynz/express_accessories/releases?q=float_accessories-v';

// A suffixed version (4.5.0-beta.1) comes before the plain one.
function compareVersions(a: string, b: string): number {
  const [coreA, coreB] = [a, b].map((version) => version.split('-')[0]);
  return (
    coreA.localeCompare(coreB, 'en', { numeric: true }) ||
    Number(a === coreA) - Number(b === coreB) ||
    a.localeCompare(b, 'en', { numeric: true })
  );
}

/** Newest first. */
export function sortVersions(versions: FirmwareVersion[]): FirmwareVersion[] {
  return [...versions].sort((a, b) => compareVersions(b.version, a.version));
}

export async function fetchFloatAccessoriesReleases(
  signal?: AbortSignal,
): Promise<FirmwareVersion[]> {
  const response = await fetch(otaUrl('/float-accessories/v1/releases'), {
    signal,
    cache: 'no-store',
  });
  if (!response.ok) throw new Error(`Failed to fetch releases: HTTP ${response.status}`);
  return sortVersions(await response.json());
}
