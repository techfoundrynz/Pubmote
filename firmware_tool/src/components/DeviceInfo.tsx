import React from 'react';
import { Download, Usb } from 'lucide-react';
import { ConnectionError, DeviceInfoData, FlashProgress } from '../types';
import { boardLabel } from '../utils/boards';
import { hasWebSerial } from '../utils/connectionError';
import { isFlashing } from '../utils/flash';
import { Dial } from './Dial';
import { Notice } from './ui/Notice';

interface Props {
  deviceInfo: DeviceInfoData;
  flashProgress: FlashProgress;
  isConnecting: boolean;
  connectionError: ConnectionError | null;
  onConnect: () => void;
  onDisconnect: () => void;
  onViewCoredump: () => Promise<void>;
  onClearCoredump: () => Promise<void>;
  onDownloadDiagnostics: () => Promise<void>;
  downloadingDiagnostics: boolean;
  /** The newest version, if it is newer than the one on the remote. */
  update?: string | null;
}

type State = React.ComponentProps<typeof Dial> & { title: string; text?: string };

// Below this width the pages follow under the details, so they start closed
const isWide = window.matchMedia('(min-width: 1024px)').matches;

function getState({ deviceInfo, flashProgress, isConnecting }: Props): State {
  if (isConnecting)
    return {
      value: 'Connecting',
      progress: 'busy',
      title: 'Connecting',
      text: 'Choose the remote in the list of your browser. It restarts once, which takes a few seconds.',
    };
  switch (flashProgress.status) {
    case 'connecting':
    case 'erasing':
      return {
        value: flashProgress.status === 'erasing' ? 'Erasing' : 'Starting',
        progress: 'busy',
        title: 'Flashing',
        text: 'Keep the cable connected and this page open.',
      };
    case 'flashing':
    case 'verifying':
      return {
        value: `${flashProgress.progress}%`,
        label: 'Writing',
        progress: flashProgress.progress,
        title: 'Flashing',
        text: 'Keep the cable connected and this page open.',
      };
    case 'complete':
      return {
        value: 'Done',
        progress: 100,
        color: '#0ead69',
        title: 'Firmware written',
        text: 'The remote restarts by itself. Connect again to change its settings.',
      };
    case 'error':
      return {
        value: 'Stopped',
        progress: 100,
        color: '#ff6369',
        title: 'Flashing stopped',
        text: 'The Flash page shows what went wrong.',
      };
  }
  if (!deviceInfo.connected)
    return hasWebSerial
      ? {
          value: 'No remote',
          title: 'Connect your remote',
          text: 'Switch it on, plug it in by USB, then choose it in the list that your browser opens.',
        }
      : {
          value: 'No access',
          title: 'Use another browser',
          text: 'This browser has no Web Serial, so it cannot reach the remote. Open this page in Chrome or Edge on a computer.',
        };
  if (deviceInfo.hasFirmware === false)
    return {
      value: 'Empty',
      label: 'No firmware',
      title: 'Ready for its first firmware',
      text: 'Nothing is installed on this remote yet. Choose your hardware and a version, then flash.',
    };
  return {
    value: deviceInfo.version || 'Unknown',
    label: 'Firmware',
    progress: 100,
    title: 'Connected',
    text: deviceInfo.version ? undefined : 'The remote did not report its version.',
  };
}

export function DeviceInfo(props: Props) {
  const { deviceInfo, flashProgress, isConnecting, connectionError, update } = props;
  const { title, text, ...dial } = getState(props);
  const flashing = isFlashing(flashProgress);
  const facts = [
    ['Hardware', deviceInfo.hardware && boardLabel(deviceInfo.hardware)],
    ['Firmware', deviceInfo.version && `${deviceInfo.version} (${deviceInfo.variant})`],
    ['Chip', deviceInfo.chipId],
    ['MAC address', deviceInfo.macAddress],
  ];

  return (
    <section
      aria-label="Your remote"
      className="grid grid-cols-[7rem_minmax(0,1fr)] content-start items-center gap-x-5 gap-y-5 sm:grid-cols-[10rem_minmax(0,1fr)] lg:grid-cols-1"
    >
      <div className="lg:w-56">
        <Dial {...dial} />
      </div>

      <div className="space-y-3">
        <div role="status" className="space-y-1">
          <h2 className="text-xl">{title}</h2>
          {text && <p className="text-sm leading-relaxed text-dim">{text}</p>}
        </div>
        {deviceInfo.connected ? (
          <button type="button" onClick={props.onDisconnect} disabled={flashing} className="btn">
            Disconnect
          </button>
        ) : (
          hasWebSerial && (
            <button
              type="button"
              onClick={props.onConnect}
              disabled={isConnecting}
              className="btn btn-primary"
            >
              <Usb aria-hidden className="h-4 w-4" />
              {isConnecting ? 'Connecting…' : 'Connect'}
            </button>
          )
        )}
      </div>

      <div className="col-span-full space-y-5 empty:hidden">
        {connectionError && (
          <Notice tone="bad" title={connectionError.title} role="alert">
            <p>{connectionError.help}</p>
          </Notice>
        )}

        {!deviceInfo.connected && !isConnecting && hasWebSerial && (
          <details open={!!connectionError} className="text-sm">
            <summary className="font-medium">The remote is not in the list</summary>
            <ul className="mt-2 list-disc space-y-1.5 pl-5 text-dim">
              <li>
                USB is off while the remote sleeps. Hold its power button for a second, or plug it
                in again.
              </li>
              <li>Try another cable. Some only charge.</li>
              <li>
                If it still does not appear, hold the BOOT button, if the board has one, while you
                plug it in.
              </li>
            </ul>
          </details>
        )}

        {update && flashProgress.status === 'idle' && (
          <p className="text-sm">
            <span className="font-semibold text-accent">Version {update} is available.</span> Choose
            it on the Flash page.
          </p>
        )}

        {deviceInfo.hasCoredump && !flashing && (
          <Notice tone="bad" title="The remote has crashed before" role="status">
            <p>It kept a report of the crash. The console can show it.</p>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() => void props.onViewCoredump()}
                className="btn btn-danger"
              >
                Show report
              </button>
              <button type="button" onClick={() => void props.onClearCoredump()} className="btn">
                Delete it
              </button>
            </div>
          </Notice>
        )}

        {deviceInfo.connected && (
          <details open={isWide} className="border-t border-line pt-4 text-sm">
            <summary className="font-medium">About this remote</summary>
            <dl className="mt-3 grid grid-cols-2 gap-x-5 gap-y-3 lg:grid-cols-1">
              {facts.map(([name, value]) => (
                <div key={name}>
                  <dt className="text-dim">{name}</dt>
                  <dd className="break-words font-medium">{value || 'Unknown'}</dd>
                </div>
              ))}
            </dl>
            <button
              type="button"
              className="btn mt-4"
              disabled={props.downloadingDiagnostics || flashing}
              onClick={() => void props.onDownloadDiagnostics()}
            >
              <Download aria-hidden className="h-4 w-4" />
              {props.downloadingDiagnostics ? 'Collecting…' : 'Download diagnostics'}
            </button>
          </details>
        )}
      </div>
    </section>
  );
}
