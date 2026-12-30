import React from 'react';
import { AlertTriangle, Check, CheckCircle2, RotateCcw, Usb, Zap } from 'lucide-react';
import { FirmwareSelector } from './FirmwareSelector';
import useDeviceTools from '../hooks/useDeviceTools';
import { FlashProgress } from './FlashProgress';
import { Notice } from './ui/Notice';
import { FirmwareFiles } from '../types';
import { cn } from '../utils/cn';
import { hasWebSerial } from '../utils/connectionError';
import { isFlashing } from '../utils/flash';
import { NEW_ISSUE_URL, QUICK_START_URL } from '../utils/links';

interface FirmwarePageProps {
  onLoadElf: (file: File) => void;
  onOpenSettings: () => void;
  onConnect: () => void;
  isConnecting: boolean;
}

const FirmwarePage: React.FC<FirmwarePageProps> = ({
  onLoadElf,
  onOpenSettings,
  onConnect,
  isConnecting,
}) => {
  const { deviceInfo, espService, flashProgress, disconnect, setFlashProgress } = useDeviceTools();
  const [selectedFirmware, setSelectedFirmware] = React.useState<FirmwareFiles | null>(null);
  const [firmwareName, setFirmwareName] = React.useState('');
  const [eraseFlash, setEraseFlash] = React.useState<boolean>(false);

  const handleSelectFirmware = React.useCallback((files: FirmwareFiles | null, name = '') => {
    setSelectedFirmware(files);
    setFirmwareName(name);
  }, []);

  React.useEffect(() => {
    if (selectedFirmware?.elf) {
      onLoadElf(selectedFirmware.elf);
    } else {
      espService.setElf(null);
    }
  }, [selectedFirmware, espService, onLoadElf]);

  const handleFlash = async () => {
    if (!selectedFirmware) return;

    try {
      setFlashProgress({ status: eraseFlash ? 'erasing' : 'connecting', progress: 0 });

      await espService.flash(selectedFirmware, eraseFlash, ({ status, progress }) => {
        setFlashProgress({
          status: 'flashing',
          progress: Math.round(progress * 100),
          detail: status,
        });
      });

      setFlashProgress({ status: 'complete', progress: 100 });
      setEraseFlash(false);
      disconnect();
    } catch (error) {
      console.error('Flash error:', error);
      setFlashProgress({
        status: 'error',
        progress: 0,
        error: error instanceof Error ? error.message : 'Unknown error occurred',
      });
    }
  };

  const handleStartAgain = () => {
    if (deviceInfo.connected) disconnect();
    setFlashProgress({ status: 'idle', progress: 0 });
  };

  const { status } = flashProgress;
  const flashing = isFlashing(flashProgress);
  const choose = deviceInfo.hardware ? 'choose a version' : 'select hardware and a version';
  const steps = [
    !deviceInfo.connected && 'connect your remote',
    !selectedFirmware && choose,
  ].filter(Boolean);
  const missing = !hasWebSerial
    ? 'Flashing requires Chrome or Edge on a computer.'
    : steps.length > 0 && `To flash, ${steps.join(' and ')}.`;

  const step1Done = deviceInfo.connected;
  const step2Done = Boolean(selectedFirmware);

  return (
    <div className="space-y-4">
      {status === 'idle' && deviceInfo.connected && deviceInfo.hasFirmware === false && (
        <Notice tone="info" title="First-time install">
          <p>Pick your hardware model and a release below, then click Flash to install Pubmote.</p>
        </Notice>
      )}

      <div className="card p-4 sm:p-5">
        {status === 'idle' && hasWebSerial && (
          <ol
            aria-label="Flashing steps"
            className="mb-4 flex flex-wrap items-center gap-x-2.5 gap-y-1 border-b border-line pb-3 text-sm"
          >
            {[
              { n: 1, label: 'Connect', done: step1Done, current: !step1Done },
              {
                n: 2,
                label: 'Firmware',
                done: step2Done,
                current: step1Done && !step2Done,
              },
              { n: 3, label: 'Flash', done: false, current: step1Done && step2Done },
            ].map((step, i) => (
              <React.Fragment key={step.n}>
                <li
                  className={cn(
                    'inline-flex items-center gap-1.5 font-medium',
                    step.done ? 'text-ok' : step.current ? 'text-ink' : 'text-muted',
                  )}
                >
                  <span
                    aria-hidden
                    className={cn(
                      'flex h-5 w-5 items-center justify-center rounded-full text-xs font-semibold',
                      step.done
                        ? 'bg-ok-soft text-ok'
                        : step.current
                          ? 'bg-accent text-on-accent'
                          : 'bg-inset text-muted ring-1 ring-line',
                    )}
                  >
                    {step.done ? <Check className="h-3 w-3" /> : step.n}
                  </span>
                  <span>{step.label}</span>
                </li>
                {i < 2 && (
                  <span aria-hidden className="text-line-strong">
                    /
                  </span>
                )}
              </React.Fragment>
            ))}
          </ol>
        )}

        {/* Kept mounted while hidden so the chosen firmware survives across a flash attempt */}
        <div hidden={status !== 'idle'}>
          <FirmwareSelector onSelectFirmware={handleSelectFirmware} deviceInfo={deviceInfo} />
        </div>

        {status === 'idle' && (
          <section className="mt-4 space-y-3 border-t border-line pt-4">
            <div className="space-y-2">
              <label className="flex w-fit cursor-pointer items-start gap-2.5">
                <input
                  type="checkbox"
                  checked={eraseFlash}
                  onChange={(e) => setEraseFlash(e.target.checked)}
                  aria-describedby="erase-help"
                  className="mt-0.5 h-4 w-4 flex-shrink-0 rounded"
                />
                <span className="text-sm font-medium text-ink">
                  Erase all data on remote before flashing
                </span>
              </label>

              <div id="erase-help" className="pl-6">
                {eraseFlash ? (
                  <Notice tone="warn" title="This permanently deletes all remote data">
                    <p>
                      Erasing wipes all settings, paired boards, joystick calibration, Wi-Fi
                      credentials, high scores, and custom games. To keep your settings,{' '}
                      <button type="button" onClick={onOpenSettings} className="link">
                        save a backup first
                      </button>
                      .
                    </p>
                  </Notice>
                ) : (
                  <p className="text-sm leading-relaxed text-dim">
                    Leave unchecked for normal updates. Settings and paired boards stay intact;
                    bundled games update from the package.
                  </p>
                )}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-3 pt-1">
              <button
                type="button"
                onClick={handleFlash}
                disabled={!!missing}
                aria-describedby={missing ? 'flash-missing' : undefined}
                className={cn(
                  'btn min-h-11 max-w-full px-5 text-sm font-semibold',
                  eraseFlash && !missing ? 'btn-danger-solid' : 'btn-primary',
                )}
              >
                <Zap aria-hidden className="h-4 w-4 flex-shrink-0" />
                <span className="min-w-0 break-words">
                  {eraseFlash ? 'Erase & Flash' : 'Flash'}
                  {firmwareName ? ` ${firmwareName}` : ''}
                </span>
              </button>

              {missing && (
                <p id="flash-missing" className="text-sm text-dim">
                  {missing}
                </p>
              )}
            </div>
          </section>
        )}

        {flashing && (
          <section className="space-y-4">
            <div>
              <h2 className="text-lg font-semibold text-ink">
                Flashing {firmwareName || 'firmware'}
              </h2>
              <p className="mt-0.5 text-sm text-dim">
                Live bootloader output is shown in the console.
              </p>
            </div>
            <FlashProgress progress={flashProgress} />
          </section>
        )}

        {status === 'complete' && (
          <section role="status" className="space-y-5">
            <div className="flex items-start gap-3">
              <div className="flex h-10 w-10 flex-shrink-0 items-center justify-center rounded-full bg-ok-soft text-ok">
                <CheckCircle2 aria-hidden className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-lg font-semibold text-ink">
                  {firmwareName ? `${firmwareName} installed` : 'Firmware installed'}
                </h2>
                <p className="mt-1 text-sm text-dim">
                  Your remote is restarting automatically. You can unplug it now, or reconnect to
                  adjust its settings.
                </p>
              </div>
            </div>

            <div className="grid gap-3 sm:grid-cols-2">
              <div className="rounded-lg border border-line bg-inset p-3.5 text-sm leading-relaxed">
                <p className="font-semibold text-ink">First install or erased?</p>
                <p className="mt-1 text-dim">
                  Calibrate the joystick and pair your board using the{' '}
                  <a
                    href={QUICK_START_URL}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="link"
                  >
                    Quick start guide
                  </a>
                  .
                </p>
              </div>
              <div className="rounded-lg border border-line bg-inset p-3.5 text-sm leading-relaxed">
                <p className="font-semibold text-ink">Still showing an older version?</p>
                <p className="mt-1 text-dim">
                  A previous Wi-Fi update may still be booting. Reconnect, back up settings, and
                  flash again with <strong className="text-ink">Erase</strong> checked.
                </p>
              </div>
            </div>

            <div className="flex flex-wrap gap-2.5">
              {hasWebSerial && (
                <button
                  type="button"
                  onClick={onConnect}
                  disabled={isConnecting}
                  className="btn btn-primary"
                >
                  <Usb aria-hidden className="h-4 w-4" />
                  <span>Reconnect remote</span>
                </button>
              )}
              <button type="button" onClick={handleStartAgain} className="btn">
                <RotateCcw aria-hidden className="h-4 w-4" />
                <span>Flash again</span>
              </button>
            </div>
          </section>
        )}

        {status === 'error' && (
          <section role="alert" className="space-y-4">
            <div className="flex items-start gap-3">
              <div className="flex h-10 w-10 flex-shrink-0 items-center justify-center rounded-full bg-bad-soft text-bad">
                <AlertTriangle aria-hidden className="h-5 w-5" />
              </div>
              <div className="min-w-0 flex-1">
                <h2 className="text-lg font-semibold text-ink">Flashing did not finish</h2>
                <p className="mt-1 text-sm text-dim">
                  Your remote can’t be permanently bricked — the chip’s built-in USB bootloader is
                  always intact.
                </p>
              </div>
            </div>

            {flashProgress.error && (
              <pre className="overflow-x-auto whitespace-pre-wrap break-words rounded-lg border border-bad/30 bg-bad-soft px-3.5 py-2.5 font-mono text-sm text-bad">
                {flashProgress.error}
              </pre>
            )}

            <ol className="space-y-2 rounded-lg border border-line bg-inset p-4 text-sm leading-relaxed text-dim">
              <li className="flex gap-2.5">
                <span className="flex h-5 w-5 flex-shrink-0 items-center justify-center rounded-full bg-raised font-semibold text-ink">
                  1
                </span>
                <span>
                  Unplug the remote and plug it back in. Try another USB cable if you have one.
                </span>
              </li>
              <li className="flex gap-2.5">
                <span className="flex h-5 w-5 flex-shrink-0 items-center justify-center rounded-full bg-raised font-semibold text-ink">
                  2
                </span>
                <span>Click Start over and reconnect — your firmware selection is still kept.</span>
              </li>
              <li className="flex gap-2.5">
                <span className="flex h-5 w-5 flex-shrink-0 items-center justify-center rounded-full bg-raised font-semibold text-ink">
                  3
                </span>
                <span>
                  If it keeps failing, save the console log and{' '}
                  <a
                    href={NEW_ISSUE_URL}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="link"
                  >
                    open an issue on GitHub
                  </a>{' '}
                  with it.
                </span>
              </li>
            </ol>

            <button type="button" onClick={handleStartAgain} className="btn btn-primary">
              <RotateCcw aria-hidden className="h-4 w-4" />
              <span>Start over</span>
            </button>
          </section>
        )}
      </div>
    </div>
  );
};

export default FirmwarePage;
