import React from 'react';
import { ChevronDown, Download, Loader2 } from 'lucide-react';
import { useFloatAccessories } from '../hooks/useFloatAccessories';
import { cn } from '../utils/cn';
import {
  availableChips,
  chipLabel,
  choosePackage,
  FLOAT_ACCESSORIES_RELEASES_URL,
  type FloatAccessoriesRelease,
  UNIVERSAL,
} from '../utils/floatAccessories';
import { QUICK_START_URL } from '../utils/links';
import { ChipFinder } from './ChipFinder';
import { PackageInstaller } from './PackageInstaller';
import { ReleaseBadge } from './ui/Badge';
import { Notice } from './ui/Notice';

const INSTALL_STEPS = [
  'Download the .vescpkg file above.',
  'Connect to your VESC Express in VESC Tool.',
  'Open “VESC Packages” on desktop, or “Package Store” on mobile.',
  'Choose “Load Custom” on desktop, or “…” → “Install from file…” on mobile.',
  'Select the downloaded .vescpkg file and install it.',
];

/** Which file is downloaded, and if it is not the one for the chosen chip. */
function PackageFile({ release, choice }: { release: FloatAccessoriesRelease; choice: string }) {
  const file = choosePackage(release, choice);
  if (!file)
    return (
      <p className="text-sm text-dim">
        {choice
          ? `This version does not run on the ${chipLabel(choice)}.`
          : 'Choose your chip to download this version.'}
      </p>
    );
  return (
    <>
      <p className="break-words font-mono text-sm text-dim">
        {/* On a phone, wrap between the parts of the name and not inside the chip or version. */}
        {file.variant.match(/[^_-]+[_-]?/g)?.map((part, index) => (
          <React.Fragment key={index}>
            {part}
            <wbr />
          </React.Fragment>
        ))}
      </p>
      {choice && choice !== UNIVERSAL && !file.chip && (
        <p className="text-sm text-warn">
          No {chipLabel(choice)} package, this is the universal one.
        </p>
      )}
      {(!choice || choice === UNIVERSAL) && !release.chips?.length && (
        <p className="text-sm text-warn">Does not run on the ESP32 and ESP32-S31.</p>
      )}
    </>
  );
}

export function FloatAccessoriesSelector() {
  const { versions, loading, failed } = useFloatAccessories();
  const [showOlder, setShowOlder] = React.useState(false);
  const [choice, setChoice] = React.useState('');
  // Choosing by hand starts the finder over, as its result is not the choice any more.
  const [manualChoices, setManualChoices] = React.useState(0);
  const choose = (chip: string) => {
    setChoice(chip);
    setManualChoices((count) => count + 1);
  };
  const [installing, setInstalling] = React.useState(false);
  const [newest, ...older] = versions;
  const newestFile = newest && choosePackage(newest, choice);
  const chips = availableChips(versions);

  return (
    <div className="card space-y-6 p-5 sm:p-6">
      <div className="space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-ink">Float Accessories</h2>
          <p className="mt-1 max-w-prose text-sm leading-relaxed text-dim">
            VESC Express package that connects your board to Pubmote and manages LEDs and BMS.
          </p>
        </div>

        {loading && (
          <div className="flex items-center gap-2 text-sm text-dim">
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
              . Pick the file with the name of your chip. The one without a chip name is universal.
            </p>
          </Notice>
        )}

        {!loading && !failed && !newest && (
          <p className="text-sm text-dim">No versions are available at the moment.</p>
        )}

        {chips.length > 0 && (
          // The finder must not end the connection that the installer uses.
          <fieldset disabled={installing} className="min-w-0 space-y-2.5">
            <label htmlFor="chip" className="block text-sm font-semibold text-ink">
              Chip of your VESC Express
            </label>
            <select
              id="chip"
              value={choice}
              onChange={(e) => choose(e.target.value)}
              className="field"
            >
              <option value="" disabled>
                Choose your chip
              </option>
              {chips.map((chip) => (
                <option key={chip} value={chip}>
                  {chipLabel(chip)}
                </option>
              ))}
              <option value={UNIVERSAL}>Universal (chip not known)</option>
            </select>
            <ChipFinder key={manualChoices} chips={chips} onChoose={setChoice} />
            {choice === UNIVERSAL && (
              <Notice tone="warn" title="The package for your chip is the better choice">
                <p>
                  The universal package can be too large. Then it installs, but does not start and
                  VESC Tool shows “Flash memory is full”.
                </p>
              </Notice>
            )}
          </fieldset>
        )}

        {newest && (
          <div className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-line bg-inset p-4">
            <div className="min-w-0 space-y-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-base font-semibold tabular-nums text-ink">
                  {newest.version}
                </span>
                <ReleaseBadge type={newest.releaseType} />
              </div>
              <p className="text-sm text-dim">
                Latest version · {new Date(newest.date).toLocaleDateString()}
              </p>
              <div id="newest-file" aria-live="polite">
                <PackageFile release={newest} choice={choice} />
              </div>
            </div>
            {newestFile ? (
              <a
                href={newestFile.zipUrl}
                target="_blank"
                rel="noopener noreferrer"
                aria-describedby="newest-file"
                className="btn btn-primary"
              >
                <Download aria-hidden className="h-4 w-4" />
                <span>Download {newest.version}</span>
              </a>
            ) : (
              <button type="button" disabled className="btn btn-primary">
                <Download aria-hidden className="h-4 w-4" />
                <span>Download {newest.version}</span>
              </button>
            )}
          </div>
        )}

        {older.length > 0 && (
          <div className="rounded-xl border border-line">
            <button
              type="button"
              onClick={() => setShowOlder((open) => !open)}
              aria-expanded={showOlder}
              className="flex w-full items-center justify-between gap-2 px-3.5 py-2.5 text-left text-sm font-medium text-dim transition-colors hover:text-ink"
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
                {older.map((release) => {
                  const file = choosePackage(release, choice);
                  return (
                    <li
                      key={release.version}
                      className="flex items-center justify-between gap-3 px-3.5 py-2.5 text-sm"
                    >
                      <div className="min-w-0 space-y-1">
                        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                          <span className="min-w-14 font-semibold tabular-nums text-ink">
                            {release.version}
                          </span>
                          <ReleaseBadge type={release.releaseType} />
                          <span className="tabular-nums text-muted">
                            {new Date(release.date).toLocaleDateString()}
                          </span>
                        </div>
                        <PackageFile release={release} choice={choice} />
                      </div>
                      {file && (
                        <a
                          href={file.zipUrl}
                          target="_blank"
                          rel="noopener noreferrer"
                          aria-label={`Download ${file.variant}`}
                          className="btn btn-ghost btn-sm flex-shrink-0 gap-1 text-accent-text hover:text-accent-text"
                        >
                          <Download aria-hidden className="h-3.5 w-3.5" />
                          <span>Download</span>
                        </a>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        )}
      </div>

      <div className="space-y-3 border-t border-line pt-5">
        <h3 className="text-sm font-semibold text-ink">Install with VESC Tool</h3>
        <ol className="space-y-2.5 text-sm leading-relaxed text-dim">
          {INSTALL_STEPS.map((step, index) => (
            <li key={step} className="flex items-start gap-2.5">
              <span className="flex h-5 w-5 flex-shrink-0 items-center justify-center rounded-full bg-inset text-xs font-semibold text-ink ring-1 ring-line">
                {index + 1}
              </span>
              <span className="pt-0.5">{step}</span>
            </li>
          ))}
        </ol>
        <p className="pt-1 text-sm text-dim">
          After installing, pair your remote with your board — see the{' '}
          <a href={QUICK_START_URL} target="_blank" rel="noopener noreferrer" className="link">
            Quick start guide
          </a>
          .
        </p>
      </div>

      <PackageInstaller
        onBusy={(busy) => {
          setInstalling(busy);
          if (busy) setManualChoices((count) => count + 1);
        }}
      />
    </div>
  );
}
