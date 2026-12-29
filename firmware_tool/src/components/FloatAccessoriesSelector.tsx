import { Tag } from 'lucide-react';
import { useFloatAccessories } from '../hooks/useFloatAccessories';
import { ReleaseType } from '../types';
import { FLOAT_ACCESSORIES_RELEASES_URL } from '../utils/floatAccessories';
import { Badge } from './ui/Badge';
import { Dropdown } from './ui/Dropdown';

export function FloatAccessoriesSelector() {
  const { versions, loading, failed } = useFloatAccessories();

  const versionOptions = versions.flatMap((version) =>
    version.variants.map((variant) => ({
      value: variant.zipUrl,
      tooltip: `Version ${version.version} (${variant.variant}) - ${new Date(version.date).toLocaleDateString()}`,
      label: (
        <div className="flex items-center justify-between w-full">
          <div className="flex-1 truncate">
            <span className="mr-2">{version.version}</span>
            <span className="text-gray-400">{variant.variant}</span>
            <span className="ml-2 text-gray-400 text-xs">
              {new Date(version.date).toLocaleDateString()}
            </span>
          </div>
          {version.releaseType === ReleaseType.Release && (
            <Badge variant="default" className="ml-2 flex-shrink-0">
              Stable
            </Badge>
          )}
          {version.releaseType === ReleaseType.Prerelease && (
            <Badge variant="warning" className="ml-2 flex-shrink-0">
              Prerelease
            </Badge>
          )}
          {version.releaseType === ReleaseType.Nightly && (
            <Badge variant="destructive" className="ml-2 flex-shrink-0">
              Nightly
            </Badge>
          )}
        </div>
      ),
    })),
  );

  const handleVersionSelect = (url: string) => {
    window.open(url, '_blank');
  };

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <h2 className="text-xl font-semibold">Float Accessories Package</h2>
        <Dropdown
          options={versionOptions}
          value=""
          onChange={(value) => handleVersionSelect(value as string)}
          label={loading ? 'Loading...' : 'Download Float Accessories'}
          icon={<Tag className="h-4 w-4" />}
          disabled={loading}
          width="fixed"
          dropdownWidth={400}
        />
      </div>
      {failed && (
        <p role="alert" className="text-sm text-yellow-500">
          The newest versions could not be loaded. Older versions are still listed above. Get the
          newest from the{' '}
          <a
            href={FLOAT_ACCESSORIES_RELEASES_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="underline"
          >
            GitHub releases
          </a>
          , choosing the file without a chip name.
        </p>
      )}
      <p>A VESC Express package for controlling LEDs, BMS and Pubmote. To install:</p>
      <div className="space-y-4">
        <div className="space-y-4 rounded-lg bg-[var(--color-bg-tertiary)] px-4">
          <ul className="p-4" style={{ listStyleType: 'decimal' }}>
            <li>Select a build to download from the dropdown above and unzip it</li>
            <li>In VESC Tool, connect to your VESC Express</li>
            <li>Navigate to "VESC Packages" on desktop, or "Package Store" on mobile</li>
            <li>Select "Load Custom" on desktop, or "..." &gt; "Install from file..." on mobile</li>
            <li>Select the unzipped Float Accessories package (.vescpkg file)</li>
            <li>Install</li>
          </ul>
        </div>
      </div>
    </div>
  );
}
