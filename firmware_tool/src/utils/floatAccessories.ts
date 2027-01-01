import type { FirmwareVersion } from '../types';
import { otaUrl } from './ota';

export const FLOAT_ACCESSORIES_RELEASES_URL =
  'https://github.com/techfoundrynz/express_accessories/releases?q=float_accessories-v';

/** The choice of the package without a chip name. */
export const UNIVERSAL = 'universal';

export interface FloatAccessoriesRelease extends FirmwareVersion {
  /** Packages that only fit one chip. Missing in the answer of an older API. */
  chips?: { chip: string; variant: string; zipUrl: string }[];
}

// Versions without packages for single chips do not run on these chips. The updater inside Float
// Accessories has the same rule.
const NEEDS_CHIP_PACKAGE = ['esp32', 'esp32s31'];

/** `esp32s3` becomes `ESP32-S3`. */
export function chipLabel(chip: string): string {
  return chip.toUpperCase().replace(/^ESP32(?=.)/, 'ESP32-');
}

/** Every chip that has a package in at least one release. */
export function availableChips(releases: FloatAccessoriesRelease[]): string[] {
  const chips = releases.flatMap((release) => (release.chips ?? []).map(({ chip }) => chip));
  return [...new Set(chips)].sort((a, b) => a.localeCompare(b, 'en', { numeric: true }));
}

/**
 * The file to download for the choice: a chip, `UNIVERSAL`, or '' for none yet. Null if the release
 * needs a choice first, or does not run on the chip. `chip` is missing for the universal package.
 */
export function choosePackage(
  { variants, chips = [] }: FloatAccessoriesRelease,
  choice: string,
): { chip?: string; variant: string; zipUrl: string } | null {
  if (choice === UNIVERSAL) return variants[0];
  if (chips.length > 0 || NEEDS_CHIP_PACKAGE.includes(choice))
    return chips.find(({ chip }) => chip === choice) ?? null;
  return variants[0];
}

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
export function sortVersions<T extends FirmwareVersion>(versions: T[]): T[] {
  return [...versions].sort((a, b) => compareVersions(b.version, a.version));
}

export async function fetchFloatAccessoriesReleases(
  signal?: AbortSignal,
): Promise<FloatAccessoriesRelease[]> {
  const response = await fetch(otaUrl('/float-accessories/v1/releases'), {
    signal,
    cache: 'no-store',
  });
  if (!response.ok) throw new Error(`Failed to fetch releases: HTTP ${response.status}`);
  const releases: FloatAccessoriesRelease[] = await response.json();
  return sortVersions(releases.filter(({ variants }) => variants.length > 0));
}
