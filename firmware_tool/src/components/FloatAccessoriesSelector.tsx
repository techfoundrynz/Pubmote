import { Download } from 'lucide-react';
import { useFloatAccessories } from '../hooks/useFloatAccessories';
import type { FirmwareVersion } from '../types';
import { FLOAT_ACCESSORIES_RELEASES_URL } from '../utils/floatAccessories';
import { QUICK_START_URL } from '../utils/links';
import { ReleaseBadge } from './ui/Badge';
import { Notice } from './ui/Notice';

const links = (versions: FirmwareVersion[]) =>
  versions.flatMap((version) => version.variants.map((variant) => ({ version, variant })));

export function FloatAccessoriesSelector() {
  const { versions, loading, failed } = useFloatAccessories();
  const [newest, ...older] = links(versions);

  return (
    <div className="space-y-8">
      <div className="space-y-4">
        <h2 className="text-2xl">Float Accessories</h2>
        <p className="max-w-prose leading-relaxed">
          This package runs on the VESC Express in your board. It connects the board to Pubmote, and
          controls LEDs and BMS.
        </p>
        {loading && <p className="text-sm text-dim">Loading versions…</p>}
        {failed && (
          <Notice tone="warn" title="The versions could not be loaded" role="alert">
            <p>
              Get the package from the{' '}
              <a
                href={FLOAT_ACCESSORIES_RELEASES_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="link"
              >
                GitHub releases
              </a>
              . Choose the file without a chip name.
            </p>
          </Notice>
        )}
        {!loading && !failed && !newest && (
          <p className="text-sm text-dim">No versions are available at the moment.</p>
        )}
        {newest && (
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <a
              href={newest.variant.zipUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="btn btn-primary"
            >
              <Download aria-hidden className="h-4 w-4" />
              Download {newest.version.version}
            </a>
            <ReleaseBadge type={newest.version.releaseType} />
            <span className="text-sm text-dim">
              {new Date(newest.version.date).toLocaleDateString()}
            </span>
          </div>
        )}
        {older.length > 0 && (
          <details className="text-sm">
            <summary className="font-medium">Older versions</summary>
            <ul className="mt-3 divide-y divide-line border-y border-line">
              {older.map(({ version, variant }) => (
                <li
                  key={variant.zipUrl}
                  className="flex flex-wrap items-center gap-x-4 gap-y-1 py-2.5"
                >
                  <a
                    href={variant.zipUrl}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="link w-16"
                  >
                    {version.version}
                  </a>
                  <span className="w-24 text-dim">
                    {new Date(version.date).toLocaleDateString()}
                  </span>
                  <ReleaseBadge type={version.releaseType} />
                </li>
              ))}
            </ul>
          </details>
        )}
      </div>

      <div className="space-y-3 border-t border-line pt-6">
        <h3 className="text-lg">Install it with VESC Tool</h3>
        <ol className="max-w-prose list-decimal space-y-2 pl-5 leading-relaxed marker:font-semibold marker:text-dim">
          <li>Download the package above.</li>
          <li>In VESC Tool, connect to your VESC Express.</li>
          <li>Open “VESC Packages” on desktop, or “Package Store” on mobile.</li>
          <li>Choose “Load Custom” on desktop, or “…” and “Install from file…” on mobile.</li>
          <li>Select the .vescpkg file that you downloaded, then install it.</li>
        </ol>
        <p className="max-w-prose text-sm text-dim">
          Then pair the remote with your board. The{' '}
          <a href={QUICK_START_URL} target="_blank" rel="noopener noreferrer" className="link">
            quick start guide
          </a>{' '}
          shows how.
        </p>
      </div>
    </div>
  );
}
