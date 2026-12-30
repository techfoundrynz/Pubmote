import React from 'react';
import { Check, Loader2 } from 'lucide-react';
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
  [ReleaseType.Release]: 'For everyone',
  [ReleaseType.Prerelease]: 'New, still being tried out',
  [ReleaseType.Nightly]: 'The latest code, may not work',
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
  /** `name` is what the user chose, for the button that flashes it. */
  onSelectFirmware: (files: FirmwareFiles | null, name?: string) => void;
  deviceInfo: DeviceInfoData;
}

export const FirmwareSelector: React.FC<FirmwareSelectorProps> = ({
  onSelectFirmware,
  deviceInfo,
}) => {
  const { versions, loading, error: fetchError } = useFirmware();
  const [files, setFiles] = React.useState(NO_FILES);
  const [board, setBoard] = React.useState('');
  const [release, setRelease] = React.useState<{ url: string; state: 'loading' | 'ready' }>();
  const [error, setError] = React.useState<{ title: string; url?: string } | null>(null);
  // Only the last choice counts, whatever order the downloads finish in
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
    // Never keep a release of other hardware
    if (release) clear();
  };

  React.useEffect(() => {
    if (!detected || detected === board) return;
    setBoard(detected);
    if (release) clear();
    // Only when a remote reports its hardware. After that, the user can choose another.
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
    onSelectFirmware(newFiles, 'your files');
  };

  const handlePackageFileChange = async (file: File) => {
    clear();
    try {
      await loadPackage(file, file.name, choice.current);
    } catch {
      setError({ title: `${file.name} is not a firmware package` });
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
      // Extract filename from URL or default
      const filename = new URL(url).searchParams.get('asset') || 'firmware.zip';
      const file = new File([blob], filename, { type: 'application/zip' });

      if (await loadPackage(file, version, current)) setRelease({ url, state: 'ready' });
    } catch (err) {
      console.error('Failed to download firmware package:', err);
      if (current !== choice.current) return;
      setRelease(undefined);
      setError({ title: `${version} could not be downloaded`, url });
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

  return (
    <section className="space-y-5">
      <h2 className="text-2xl">Choose the firmware</h2>

      <div className="space-y-1.5">
        <label htmlFor="board" className="block text-sm font-medium">
          Hardware
        </label>
        <select
          id="board"
          value={board}
          onChange={(e) => handleBoardChange(e.target.value)}
          disabled={boards.length === 0}
          aria-describedby="board-help"
          className="field max-w-md"
        >
          <option value="" disabled>
            {loading ? 'Loading…' : 'Choose your hardware'}
          </option>
          {boards.map((id) => (
            <option key={id} value={id}>
              {boardLabel(id)}
            </option>
          ))}
        </select>
        <p id="board-help" className="max-w-prose text-sm text-dim">
          {board && board === detected
            ? 'Your remote reported this.'
            : !detected && !board
              ? deviceInfo.hasFirmware === false
                ? 'An empty remote cannot report this, so choose it yourself.'
                : 'A connected remote that has firmware reports this by itself.'
              : 'It must match your remote, or the screen may stay dark.'}
          {board.startsWith('leafblaster') &&
            board !== detected &&
            ' This one comes with two kinds of display. If the picture is dark or shifted, flash the other one.'}
        </p>
        {detected && board !== detected && (
          <div className="pt-2">
            <Notice tone="warn" title={`Your remote reported ${boardLabel(detected)}`}>
              <p>Only go on if you know that this is wrong.</p>
            </Notice>
          </div>
        )}
      </div>

      {fetchError && (
        <Notice tone="bad" title="The list of versions could not be loaded" role="alert">
          <p>
            {fetchError}. Reload the page to try again, or use a file from the{' '}
            <a
              href="https://github.com/techfoundrynz/Pubmote/releases"
              target="_blank"
              rel="noopener noreferrer"
              className="link"
            >
              GitHub releases
            </a>
            .
          </p>
        </Notice>
      )}

      {board && !loading && !fetchError && (
        <div role="radiogroup" aria-label="Version" className="space-y-1.5">
          <p aria-hidden className="text-sm font-medium">
            Version
          </p>
          {releases.length === 0 && (
            <p className="text-sm text-dim">There is no release for this hardware.</p>
          )}
          {releases.length > 0 && (
            <div className="divide-y divide-line overflow-hidden rounded-md border border-line bg-surface">
              {releases.map(({ url, version, date, releaseType }) => {
                const selected = release?.url === url;
                return (
                  <label
                    key={url}
                    className={cn(
                      'flex cursor-pointer flex-wrap items-center gap-x-3 gap-y-1 px-4 py-3 text-sm hover:bg-raised',
                      selected && 'bg-raised',
                    )}
                  >
                    <input
                      type="radio"
                      name="release"
                      checked={selected}
                      onChange={() => void handleReleaseSelect(url, version)}
                      className="h-4 w-4"
                    />
                    <span className="min-w-16 font-display text-base font-semibold">{version}</span>
                    <ReleaseBadge type={releaseType} />
                    <span className="text-dim">
                      {sameVersion(version, deviceInfo.version)
                        ? 'On your remote now'
                        : RELEASE_HINTS[releaseType]}
                    </span>
                    <span className="ml-auto flex items-center gap-2 text-dim">
                      {selected && release.state === 'loading' && (
                        <>
                          <Loader2 aria-hidden className="h-4 w-4 animate-spin" />
                          Downloading…
                        </>
                      )}
                      {selected && release.state === 'ready' && (
                        <>
                          <Check aria-hidden className="h-4 w-4 text-ok" />
                          Ready
                        </>
                      )}
                      {!selected && new Date(date).toLocaleDateString()}
                    </span>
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
              Choose it again, or{' '}
              <a href={error.url} target="_blank" rel="noopener noreferrer" className="link">
                download the file yourself
              </a>{' '}
              and open it below.
            </p>
          ) : (
            <p>
              Choose the .zip of a release. It contains bootloader.bin, partitions.bin and
              firmware.bin.
            </p>
          )}
        </Notice>
      )}

      <details>
        <summary className="text-sm font-medium">Use files from your computer</summary>
        <div className="mt-2 divide-y divide-line border-y border-line">
          <FileInput
            label="Firmware package (.zip)"
            file={files.zip}
            onChange={(file) => void handlePackageFileChange(file)}
            accept=".zip"
          />
          {INDIVIDUAL_FILES.map(([type, label]) => (
            <FileInput
              key={type}
              label={label}
              file={files[type] ?? null}
              onChange={handleIndividualFileChange(type)}
            />
          ))}
        </div>
        <p className="mt-2 text-sm text-dim">
          A package has everything. Separate files are for development: only the files listed here
          are written.
        </p>
      </details>
    </section>
  );
};
