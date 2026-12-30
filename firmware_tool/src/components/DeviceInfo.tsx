import React from 'react';
import { ArrowUpRight, ChevronDown, Download, Loader2 } from 'lucide-react';
import { ConnectionError, DeviceInfoData, FlashProgress } from '../types';
import { boardLabel } from '../utils/boards';
import { cn } from '../utils/cn';
import { hasWebSerial } from '../utils/connectionError';
import { isFlashing } from '../utils/flash';
import { Dial, DialProps } from './Dial';
import { Notice } from './ui/Notice';

interface Props {
  deviceInfo: DeviceInfoData;
  flashProgress: FlashProgress;
  isConnecting: boolean;
  connectionError: ConnectionError | null;
  onViewCoredump: () => Promise<void>;
  onClearCoredump: () => Promise<void>;
  onDownloadDiagnostics: () => Promise<void>;
  downloadingDiagnostics: boolean;
  onOpenFlash?: () => void;
  /** The newest release version, if newer than what is on the remote. */
  update?: string | null;
}

type StatusView = DialProps & { title: string; subtitle: string };

function getStatusView({ deviceInfo, flashProgress, isConnecting }: Props): StatusView {
  if (isConnecting) {
    return {
      value: '…',
      progress: 'busy',
      title: 'Connecting to remote…',
      subtitle: 'Pick your remote in the browser prompt. It restarts once during setup.',
    };
  }
  switch (flashProgress.status) {
    case 'connecting':
    case 'erasing':
      return {
        value: '…',
        progress: 'busy',
        color: flashProgress.status === 'erasing' ? '#f6be42' : '#3898ff',
        title: flashProgress.status === 'erasing' ? 'Erasing flash' : 'Bootloader active',
        subtitle: 'Do not disconnect the USB cable.',
      };
    case 'flashing':
    case 'verifying':
      return {
        value: `${flashProgress.progress}%`,
        progress: flashProgress.progress,
        title: deviceInfo.hardware ? boardLabel(deviceInfo.hardware) : 'Flashing remote',
        subtitle: 'Writing firmware · Do not disconnect USB.',
      };
    case 'complete':
      return {
        value: 'OK',
        progress: 100,
        color: '#3cd070',
        title: 'Firmware installed',
        subtitle: 'Remote is rebooting automatically.',
      };
    case 'error':
      return {
        value: '!',
        progress: 100,
        color: '#ff6369',
        title: 'Flashing stopped',
        subtitle: 'Follow the recovery steps on the Flash tab.',
      };
  }
  if (!deviceInfo.connected) {
    return hasWebSerial
      ? {
          value: '—',
          title: 'No remote connected',
          subtitle: 'Power on your remote, plug in USB, and click Connect.',
        }
      : {
          value: '!',
          progress: 100,
          color: '#f6be42',
          title: 'Browser unsupported',
          subtitle: 'Web Serial is required to connect to your remote.',
        };
  }
  if (deviceInfo.hasFirmware === false) {
    return {
      value: 'NEW',
      progress: 100,
      color: '#f6be42',
      title: 'Fresh chip detected',
      subtitle: 'Bootloader mode · No firmware installed yet.',
    };
  }
  return {
    value: deviceInfo.version ? deviceInfo.version.replace(/^v/, '') : 'ON',
    progress: 100,
    color: '#3cd070',
    title: deviceInfo.hardware ? boardLabel(deviceInfo.hardware) : 'Remote connected',
    subtitle: deviceInfo.version
      ? `Firmware v${deviceInfo.version.replace(/^v/, '')}${deviceInfo.variant ? ` · ${deviceInfo.variant}` : ''}`
      : 'Connected over USB serial',
  };
}

export function DeviceInfo(props: Props) {
  const { deviceInfo, flashProgress, isConnecting, connectionError, update, onOpenFlash } = props;
  const { title, subtitle, ...dial } = getStatusView(props);
  const flashing = isFlashing(flashProgress);
  const [showHelp, setShowHelp] = React.useState(false);
  const [mobileDetailsOpen, setMobileDetailsOpen] = React.useState(false);

  React.useEffect(() => {
    if (connectionError) setShowHelp(true);
  }, [connectionError]);

  const showTroubleshooting =
    !deviceInfo.connected && !isConnecting && hasWebSerial && flashProgress.status !== 'complete';

  return (
    <section aria-label="Remote status" className="card p-3.5">
      <div className="flex items-center gap-3.5">
        <Dial {...dial} />
        <div role="status" className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
            <h2 className="truncate text-[15px] font-semibold leading-snug text-ink">{title}</h2>
            {deviceInfo.connected &&
              update &&
              flashProgress.status === 'idle' &&
              (onOpenFlash ? (
                <button
                  type="button"
                  onClick={onOpenFlash}
                  className="inline-flex items-center gap-0.5 rounded-full bg-accent-soft px-2 py-0.5 text-[11px] font-semibold text-accent-text transition-colors hover:bg-accent hover:text-on-accent"
                >
                  <span>v{update} available</span>
                  <ArrowUpRight aria-hidden className="h-3 w-3" />
                </button>
              ) : (
                <span className="inline-flex items-center rounded-full bg-accent-soft px-2 py-0.5 text-[11px] font-semibold text-accent-text">
                  v{update} available
                </span>
              ))}
          </div>
          <p className="mt-0.5 text-xs leading-relaxed text-dim">{subtitle}</p>
        </div>
      </div>

      {/* Unsupported browser guidance */}
      {!deviceInfo.connected && !hasWebSerial && (
        <Notice tone="warn" title="Open in Chrome or Edge on desktop" className="mt-3.5">
          <p>
            This browser doesn’t support Web Serial, so it can’t connect to USB devices. You can
            still download Float Accessories here.
          </p>
        </Notice>
      )}

      {/* Persistent connection error */}
      {connectionError && (
        <Notice tone="bad" title={connectionError.title} role="alert" className="mt-3.5">
          <p>{connectionError.help}</p>
        </Notice>
      )}

      {/* Expandable USB troubleshooting when disconnected */}
      {showTroubleshooting && (
        <div className="mt-3 border-t border-line pt-2.5">
          <button
            type="button"
            onClick={() => setShowHelp((open) => !open)}
            aria-expanded={showHelp}
            className="flex w-full items-center justify-between gap-2 rounded-md py-1 text-left text-xs font-medium text-dim transition-colors hover:text-ink"
          >
            <span>Remote not showing up in the list?</span>
            <ChevronDown
              aria-hidden
              className={cn(
                'h-3.5 w-3.5 flex-shrink-0 transition-transform duration-150',
                showHelp && 'rotate-180',
              )}
            />
          </button>
          {showHelp && (
            <ul className="mt-2 list-disc space-y-1.5 pl-4 text-xs leading-relaxed text-dim">
              <li>
                USB turns off while the remote sleeps. Hold the power button for a second, or replug
                the cable.
              </li>
              <li>Try a different USB cable — some cables only carry power, not data.</li>
              <li>
                If it still doesn’t appear, hold the board’s{' '}
                <strong className="text-ink">BOOT</strong> button while plugging it in.
              </li>
            </ul>
          )}
        </div>
      )}

      {/* Crash dump alert */}
      {deviceInfo.hasCoredump && !flashing && (
        <Notice
          tone="bad"
          title="Crash report saved on remote"
          role="status"
          className="mt-2.5 py-2.5"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>A previous crash log is ready to inspect.</span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => void props.onViewCoredump()}
                className="btn btn-danger btn-sm"
              >
                Show report
              </button>
              <button
                type="button"
                onClick={() => void props.onClearCoredump()}
                className="btn btn-sm"
              >
                Clear
              </button>
            </div>
          </div>
        </Notice>
      )}

      {/* Connected hardware details & diagnostics */}
      {deviceInfo.connected && (
        <div className="mt-2.5 border-t border-line pt-2.5">
          {/* Mobile collapsible toggle; desktop always shows details */}
          <button
            type="button"
            onClick={() => setMobileDetailsOpen((open) => !open)}
            aria-expanded={mobileDetailsOpen}
            className="flex w-full items-center justify-between gap-2 rounded-md py-0.5 text-left text-xs font-medium text-dim hover:text-ink lg:hidden"
          >
            <span>Hardware specs & diagnostics</span>
            <ChevronDown
              aria-hidden
              className={cn(
                'h-3.5 w-3.5 flex-shrink-0 transition-transform duration-150',
                mobileDetailsOpen && 'rotate-180',
              )}
            />
          </button>

          <div className={cn(mobileDetailsOpen ? 'mt-2.5 block' : 'hidden lg:block')}>
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-line bg-inset px-3 py-2 text-xs">
              <dl className="flex min-w-0 flex-1 flex-wrap gap-x-5 gap-y-1.5">
                <div className="min-w-0">
                  <dt className="text-[10px] font-medium uppercase tracking-wider text-muted">
                    Chip
                  </dt>
                  <dd className="mt-0.5 font-mono text-[11px] font-medium text-ink">
                    {deviceInfo.chipId || 'Unknown'}
                  </dd>
                </div>
                <div className="min-w-0">
                  <dt className="text-[10px] font-medium uppercase tracking-wider text-muted">
                    MAC
                  </dt>
                  <dd className="mt-0.5 font-mono text-[11px] font-medium tabular-nums text-ink">
                    {deviceInfo.macAddress || 'Unknown'}
                  </dd>
                </div>
              </dl>

              <button
                type="button"
                className="btn btn-sm flex-shrink-0"
                disabled={props.downloadingDiagnostics || flashing}
                onClick={() => void props.onDownloadDiagnostics()}
              >
                {props.downloadingDiagnostics ? (
                  <Loader2 aria-hidden className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download aria-hidden className="h-3.5 w-3.5" />
                )}
                <span>{props.downloadingDiagnostics ? 'Collecting…' : 'Diagnostics'}</span>
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
