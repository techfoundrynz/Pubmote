import React from 'react';
import { ChevronDown, Download, Loader2 } from 'lucide-react';
import { useFloatAccessories } from '../hooks/useFloatAccessories';
import type { FirmwareVersion } from '../types';
import { cn } from '../utils/cn';
import { FLOAT_ACCESSORIES_RELEASES_URL } from '../utils/floatAccessories';
import { QUICK_START_URL } from '../utils/links';
import { ReleaseBadge } from './ui/Badge';
import { Notice } from './ui/Notice';

const links = (versions: FirmwareVersion[]) =>
  versions.flatMap((version) => version.variants.map((variant) => ({ version, variant })));

const INSTALL_STEPS = [
  'Download the .vescpkg file above.',
  'Connect to your VESC Express in VESC Tool.',
  'Open “VESC Packages” on desktop, or “Package Store” on mobile.',
  'Choose “Load Custom” on desktop, or “…” → “Install from file…” on mobile.',
  'Select the downloaded .vescpkg file and install it.',
];

export function FloatAccessoriesSelector() {
  const { versions, loading, failed } = useFloatAccessories();
  const [showOlder, setShowOlder] = React.useState(false);
  const [newest, ...older] = links(versions);

  return (
    <div className="card space-y-6 p-5 sm:p-6">
      <div className="space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-ink">Float Accessories</h2>
          <p className="mt-1 max-w-prose text-xs leading-relaxed text-dim">
            VESC Express package that connects your board to Pubmote and manages LEDs and BMS.
          </p>
        </div>

        {loading && (
          <div className="flex items-center gap-2 text-xs text-dim">
            <Loader2 aria-hidden className="h-4 w-4 animate-spin text-accent-text" />
            <span>Loading releases…</span>
          </div>
        )}

        {failed && (
          <Notice tone="warn" title="Could not load versions" role="alert">
            <p>
              Download the package directly from{' '}
              <a
                href={FLOAT_ACCESSORIES_RELEASES_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="link"
              >
                GitHub Releases
              </a>
              . Pick the universal file without a chip name.
            </p>
          </Notice>
        )}

        {!loading && !failed && !newest && (
          <p className="text-xs text-dim">No versions are available at the moment.</p>
        )}

        {newest && (
          <div className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-line bg-inset p-4">
            <div className="space-y-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-base font-semibold tabular-nums text-ink">
                  {newest.version.version}
                </span>
                <ReleaseBadge type={newest.version.releaseType} />
              </div>
              <p className="text-xs text-dim">
                Latest universal package · {new Date(newest.version.date).toLocaleDateString()}
              </p>
            </div>
            <a
              href={newest.variant.zipUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="btn btn-primary"
            >
              <Download aria-hidden className="h-4 w-4" />
              <span>Download {newest.version.version}</span>
            </a>
          </div>
        )}

        {older.length > 0 && (
          <div className="rounded-xl border border-line">
            <button
              type="button"
              onClick={() => setShowOlder((open) => !open)}
              aria-expanded={showOlder}
              className="flex w-full items-center justify-between gap-2 px-3.5 py-2.5 text-left text-xs font-medium text-dim transition-colors hover:text-ink"
            >
              <span>Older versions ({older.length})</span>
              <ChevronDown
                aria-hidden
                className={cn(
                  'h-4 w-4 flex-shrink-0 transition-transform duration-150',
                  showOlder && 'rotate-180',
                )}
              />
            </button>
            {showOlder && (
              <ul className="divide-y divide-line border-t border-line">
                {older.map(({ version, variant }) => (
                  <li
                    key={variant.zipUrl}
                    className="flex items-center justify-between gap-3 px-3.5 py-2.5 text-xs"
                  >
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                      <span className="min-w-14 font-semibold tabular-nums text-ink">
                        {version.version}
                      </span>
                      <ReleaseBadge type={version.releaseType} />
                      <span className="tabular-nums text-muted">
                        {new Date(version.date).toLocaleDateString()}
                      </span>
                    </div>
                    <a
                      href={variant.zipUrl}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="btn btn-ghost btn-sm gap-1 text-accent-text hover:text-accent-text"
                    >
                      <Download aria-hidden className="h-3.5 w-3.5" />
                      <span>Download</span>
                    </a>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </div>

      <div className="space-y-3 border-t border-line pt-5">
        <h3 className="text-sm font-semibold text-ink">Install with VESC Tool</h3>
        <ol className="space-y-2.5 text-xs leading-relaxed text-dim">
          {INSTALL_STEPS.map((step, index) => (
            <li key={step} className="flex items-start gap-2.5">
              <span className="flex h-5 w-5 flex-shrink-0 items-center justify-center rounded-full bg-inset text-[11px] font-semibold text-ink ring-1 ring-line">
                {index + 1}
              </span>
              <span className="pt-0.5">{step}</span>
            </li>
          ))}
        </ol>
        <p className="pt-1 text-xs text-dim">
          After installing, pair your remote with your board — see the{' '}
          <a href={QUICK_START_URL} target="_blank" rel="noopener noreferrer" className="link">
            Quick start guide
          </a>
          .
        </p>
      </div>
    </div>
  );
}
