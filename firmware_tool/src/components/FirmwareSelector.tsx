import React from 'react';
import { Check, ChevronDown, Download, FolderOpen, Loader2 } from 'lucide-react';
import { DeviceInfoData, FirmwareFiles, ReleaseType } from '../types';
import { useFirmware } from '../hooks/useFirmware';
import { boardLabel } from '../utils/boards';
import { cn } from '../utils/cn';
import JSZip from 'jszip';
import { FileInput } from './FileInput';
import { ReleaseBadge } from './ui/Badge';
import { Notice } from './ui/Notice';

const NO_FILES: FirmwareFiles & { zip: File | null } = {
  bootloader: null,
  partitionTable: null,
  application: null,
  elf: null,
  littlefs: null,
  zip: null,
};

const RELEASE_HINTS = {
  [ReleaseType.Release]: 'Recommended for daily riding',
  [ReleaseType.Prerelease]: 'Preview build for testing',
  [ReleaseType.Nightly]: 'Latest dev build, may be unstable',
};

const INDIVIDUAL_FILES = [
  ['bootloader', 'Bootloader'],
  ['partitionTable', 'Partition table'],
  ['application', 'Application'],
  ['littlefs', 'Games (LittleFS)'],
] as const;

const sameVersion = (a: string, b?: string) => a.replace(/^v/, '') === b?.replace(/^v/, '');

const extractFirmwareFiles = async (file: File): Promise<FirmwareFiles> => {
  try {
    const zip = new JSZip();
    const contents = await zip.loadAsync(file);

    const bootloaderFile = contents.file('bootloader.bin');
    const partitionsFile = contents.file('partitions.bin');
    const firmwareFile = contents.file('firmware.bin');
    const elfFile = contents.file('firmware.elf');
    const littlefsFile = contents.file('littlefs.bin');

    if (!bootloaderFile || !partitionsFile || !firmwareFile) {
      throw new Error('Invalid firmware package - missing required files');
    }

    const promises: Promise<Blob>[] = [
      bootloaderFile.async('blob'),
      partitionsFile.async('blob'),
      firmwareFile.async('blob'),
    ];

    if (elfFile) {
      promises.push(elfFile.async('blob'));
    }

    const blobs = await Promise.all(promises);

    const [bootloaderBlob, partitionsBlob, firmwareBlob] = blobs;
    const elfBlob = elfFile ? blobs[3] : null;

    const littlefsBlob = littlefsFile ? await littlefsFile.async('blob') : null;

    return {
      littlefs: littlefsBlob ? new File([littlefsBlob], 'littlefs.bin') : null,
      bootloader: new File([bootloaderBlob], 'bootloader.bin', {
        type: 'application/octet-stream',
      }),
      partitionTable: new File([partitionsBlob], 'partitions.bin', {
        type: 'application/octet-stream',
      }),
      application: new File([firmwareBlob], 'firmware.bin', {
        type: 'application/octet-stream',
      }),
      elf: elfBlob
        ? new File([elfBlob], 'firmware.elf', {
            type: 'application/octet-stream',
          })
        : null,
    };
  } catch (error) {
    console.error('Failed to extract firmware files:', error);
    throw new Error('Invalid firmware package');
  }
};

interface FirmwareSelectorProps {
  /** `name` is what the user chose, shown on the Flash button. */
  onSelectFirmware: (files: FirmwareFiles | null, name?: string) => void;
  deviceInfo: DeviceInfoData;
}

export const FirmwareSelector: React.FC<FirmwareSelectorProps> = ({
  onSelectFirmware,
  deviceInfo,
}) => {
  const { versions, loading, error: fetchError } = useFirmware();
  const [sourceMode, setSourceMode] = React.useState<'releases' | 'local'>('releases');
  const [showIndividual, setShowIndividual] = React.useState(false);
  const [files, setFiles] = React.useState(NO_FILES);
  const [board, setBoard] = React.useState('');
  const [release, setRelease] = React.useState<{ url: string; state: 'loading' | 'ready' }>();
  const [error, setError] = React.useState<{ title: string; url?: string } | null>(null);
  // Only the last choice counts, regardless of download completion order
  const choice = React.useRef(0);
  const detected = deviceInfo.hardware;

  const clear = React.useCallback(() => {
    ++choice.current;
    setFiles(NO_FILES);
    setRelease(undefined);
    setError(null);
    onSelectFirmware(null);
  }, [onSelectFirmware]);

  const handleBoardChange = (next: string) => {
    setBoard(next);
    // Never keep a release belonging to different hardware
    if (release) clear();
  };

  React.useEffect(() => {
    if (!detected || detected === board) return;
    setBoard(detected);
    if (release) clear();
    // Auto-select once when the remote reports its hardware; user can override afterward.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [detected]);

  const loadPackage = async (file: File, name: string, current: number) => {
    const extracted = await extractFirmwareFiles(file);
    if (current !== choice.current) return false;
    setFiles({ ...extracted, zip: file });
    onSelectFirmware(extracted, name);
    return true;
  };

  const handleIndividualFileChange = (type: keyof FirmwareFiles) => (file: File) => {
    ++choice.current;
    const newFiles = { ...files, [type]: file, zip: null };
    setFiles(newFiles);
    setRelease(undefined);
    setError(null);
    onSelectFirmware(newFiles, 'local files');
  };

  const handlePackageFileChange = async (file: File) => {
    clear();
    try {
      await loadPackage(file, file.name, choice.current);
    } catch {
      setError({ title: `${file.name} is not a valid firmware package` });
    }
  };

  const handleReleaseSelect = async (url: string, version: string) => {
    clear();
    const current = choice.current;
    setRelease({ url, state: 'loading' });
    try {
      const response = await fetch(url, { cache: 'no-store' });
      if (!response.ok) throw new Error(`Download failed: ${response.statusText}`);

      const blob = await response.blob();
      const filename = new URL(url).searchParams.get('asset') || 'firmware.zip';
      const file = new File([blob], filename, { type: 'application/zip' });

      if (await loadPackage(file, version, current)) setRelease({ url, state: 'ready' });
    } catch (err) {
      console.error('Failed to download firmware package:', err);
      if (current !== choice.current) return;
      setRelease(undefined);
      setError({ title: `Could not download ${version}`, url });
    }
  };

  const boards = [
    ...new Set([
      ...(detected ? [detected] : []),
      ...versions.flatMap((version) => version.variants.map((variant) => variant.variant)),
    ]),
  ].sort();

  const releases = versions.flatMap((version) =>
    version.variants
      .filter((variant) => variant.variant === board)
      .map((variant) => ({ ...version, url: variant.zipUrl })),
  );

  const localFileCount = release
    ? 0
    : (files.zip ? 1 : 0) +
      (!files.zip ? INDIVIDUAL_FILES.filter(([type]) => Boolean(files[type])).length : 0);

  return (
    <div className="space-y-4">
      {/* Header + source mode toggle */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-ink">Select firmware</h2>
          <p className="mt-0.5 text-xs text-dim">
            Download an official build or flash a local package.
          </p>
        </div>

        <div
          role="group"
          aria-label="Firmware source"
          className="inline-flex rounded-lg border border-line bg-inset p-0.5 text-xs font-medium"
        >
          <button
            type="button"
            aria-pressed={sourceMode === 'releases'}
            onClick={() => setSourceMode('releases')}
            className={cn(
              'inline-flex items-center gap-1.5 rounded-md px-2.5 py-1.5 transition-colors',
              sourceMode === 'releases'
                ? 'bg-surface text-ink shadow-sm'
                : 'text-dim hover:text-ink',
            )}
          >
            <Download aria-hidden className="h-3.5 w-3.5" />
            <span>Releases</span>
          </button>
          <button
            type="button"
            aria-pressed={sourceMode === 'local'}
            onClick={() => setSourceMode('local')}
            className={cn(
              'inline-flex items-center gap-1.5 rounded-md px-2.5 py-1.5 transition-colors',
              sourceMode === 'local' ? 'bg-surface text-ink shadow-sm' : 'text-dim hover:text-ink',
            )}
          >
            <FolderOpen aria-hidden className="h-3.5 w-3.5" />
            <span>Local files</span>
            {localFileCount > 0 && (
              <span className="rounded-full bg-ok-soft px-1.5 text-[10px] font-semibold text-ok">
                {localFileCount}
              </span>
            )}
          </button>
        </div>
      </div>

      {sourceMode === 'releases' ? (
        <div className="space-y-3.5">
          {/* Hardware model selector */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between gap-2">
              <label htmlFor="board" className="text-xs font-semibold text-ink">
                Hardware model
              </label>
              {board && board === detected && (
                <span className="inline-flex items-center gap-1 rounded-full bg-ok-soft px-2 py-0.5 text-[11px] font-medium text-ok">
                  <Check aria-hidden className="h-3 w-3" />
                  Auto-detected
                </span>
              )}
            </div>
            <select
              id="board"
              value={board}
              onChange={(e) => handleBoardChange(e.target.value)}
              disabled={boards.length === 0}
              aria-describedby="board-help"
              className="field"
            >
              <option value="" disabled>
                {loading ? 'Loading hardware models…' : 'Choose your hardware model'}
              </option>
              {boards.map((id) => (
                <option key={id} value={id}>
                  {boardLabel(id)}
                </option>
              ))}
            </select>
            <p id="board-help" className="text-xs leading-relaxed text-dim">
              {board && board === detected
                ? 'Matched automatically from your connected remote.'
                : !detected && !board
                  ? deviceInfo.hasFirmware === false
                    ? 'A fresh chip cannot report its model — select your hardware manually.'
                    : 'Connect a remote with firmware to auto-detect, or pick your model here.'
                  : 'Make sure this matches your board, otherwise the screen may stay blank.'}
              {board.startsWith('leafblaster') &&
                board !== detected &&
                ' Leafblaster uses two display variants; if the screen is dark or shifted, flash the other driver.'}
            </p>
            {detected && board !== detected && (
              <Notice
                tone="warn"
                title={`Remote reported ${boardLabel(detected)}`}
                className="mt-2"
              >
                <p>
                  Only flash a different hardware build if you’re sure the reported model is wrong.
                </p>
              </Notice>
            )}
          </div>

          {fetchError && (
            <Notice tone="bad" title="Could not load firmware releases" role="alert">
              <p>
                {fetchError}. Reload to try again, or download a package from{' '}
                <a
                  href="https://github.com/techfoundrynz/Pubmote/releases"
                  target="_blank"
                  rel="noopener noreferrer"
                  className="link"
                >
                  GitHub Releases
                </a>{' '}
                and flash it via{' '}
                <button type="button" onClick={() => setSourceMode('local')} className="link">
                  Local files
                </button>
                .
              </p>
            </Notice>
          )}

          {/* Version picker */}
          {board && !loading && !fetchError && (
            <div role="radiogroup" aria-label="Firmware version" className="space-y-1.5">
              <p aria-hidden className="text-xs font-semibold text-ink">
                Version
              </p>
              {releases.length === 0 ? (
                <p className="rounded-lg border border-line bg-inset px-3.5 py-3 text-xs text-dim">
                  No official builds are available for this hardware model yet.
                </p>
              ) : (
                <div className="space-y-1.5">
                  {releases.map(({ url, version, date, releaseType }) => {
                    const selected = release?.url === url;
                    const installed = sameVersion(version, deviceInfo.version);
                    return (
                      <label
                        key={url}
                        className={cn(
                          'flex cursor-pointer items-center gap-3 rounded-xl border px-3.5 py-2.5 transition-colors',
                          selected
                            ? 'border-accent-text/60 bg-accent-soft/65'
                            : 'border-line bg-inset/50 hover:border-line-strong hover:bg-raised/60',
                        )}
                      >
                        <input
                          type="radio"
                          name="release"
                          checked={selected}
                          onChange={() => void handleReleaseSelect(url, version)}
                          className="h-4 w-4 flex-shrink-0"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                            <span className="text-sm font-semibold tabular-nums text-ink">
                              {version}
                            </span>
                            <ReleaseBadge type={releaseType} />
                            {installed && (
                              <span className="rounded-full border border-line-strong bg-surface px-2 py-0.5 text-[11px] font-medium text-dim">
                                Installed
                              </span>
                            )}
                          </div>
                          <p className="mt-0.5 text-xs text-dim">
                            {installed
                              ? 'Currently running on your remote'
                              : RELEASE_HINTS[releaseType]}
                          </p>
                        </div>

                        <div className="flex flex-shrink-0 items-center gap-1.5 text-xs tabular-nums">
                          {selected && release.state === 'loading' ? (
                            <span className="inline-flex items-center gap-1.5 font-medium text-accent-text">
                              <Loader2 aria-hidden className="h-3.5 w-3.5 animate-spin" />
                              <span className="hidden sm:inline">Downloading…</span>
                            </span>
                          ) : selected && release.state === 'ready' ? (
                            <span className="inline-flex items-center gap-1 font-semibold text-ok">
                              <Check aria-hidden className="h-3.5 w-3.5" />
                              <span>Ready</span>
                            </span>
                          ) : (
                            <span className="whitespace-nowrap text-muted">
                              {new Date(date).toLocaleDateString()}
                            </span>
                          )}
                        </div>
                      </label>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {error && (
            <Notice tone="bad" title={error.title} role="alert">
              {error.url ? (
                <p>
                  Select the version again to retry, or{' '}
                  <a href={error.url} target="_blank" rel="noopener noreferrer" className="link">
                    download the package manually
                  </a>{' '}
                  and open it under{' '}
                  <button type="button" onClick={() => setSourceMode('local')} className="link">
                    Local files
                  </button>
                  .
                </p>
              ) : (
                <p>
                  Select a release .zip containing bootloader.bin, partitions.bin, and firmware.bin.
                </p>
              )}
            </Notice>
          )}
        </div>
      ) : (
        <div className="space-y-4">
          <FileInput
            featured
            label="Firmware package (.zip)"
            file={files.zip}
            onChange={(file) => void handlePackageFileChange(file)}
            accept=".zip"
          />

          {error && (
            <Notice tone="bad" title={error.title} role="alert">
              <p>
                A release package (.zip) must contain bootloader.bin, partitions.bin, and
                firmware.bin.
              </p>
            </Notice>
          )}

          <div className="rounded-xl border border-line bg-inset/40">
            <button
              type="button"
              onClick={() => setShowIndividual((open) => !open)}
              aria-expanded={showIndividual}
              className="flex w-full items-center justify-between gap-2 px-3.5 py-2.5 text-left text-xs font-medium text-dim transition-colors hover:text-ink"
            >
              <span>Flash individual .bin partitions (development)</span>
              <ChevronDown
                aria-hidden
                className={cn(
                  'h-4 w-4 flex-shrink-0 transition-transform duration-150',
                  showIndividual && 'rotate-180',
                )}
              />
            </button>
            {showIndividual && (
              <div className="border-t border-line px-1.5 py-1.5">
                <div className="divide-y divide-line">
                  {INDIVIDUAL_FILES.map(([type, label]) => (
                    <FileInput
                      key={type}
                      label={label}
                      file={files[type] ?? null}
                      onChange={handleIndividualFileChange(type)}
                    />
                  ))}
                </div>
                <p className="px-3 pb-2 pt-1.5 text-[11px] text-muted">
                  Only the partition files chosen above will be written to flash.
                </p>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
