import React from 'react';
import { AlertTriangle, CheckCircle, Zap } from 'lucide-react';
import { FirmwareSelector } from './FirmwareSelector';
import useDeviceTools from '../hooks/useDeviceTools';
import { FlashProgress } from './FlashProgress';
import { Notice } from './ui/Notice';
import { FirmwareFiles } from '../types';
import { hasWebSerial } from '../utils/connectionError';
import { isFlashing } from '../utils/flash';
import { QUICK_START_URL } from '../utils/links';

interface FirmwarePageProps {
  onLoadElf: (file: File) => void;
  onOpenSettings: () => void;
}

const FirmwarePage: React.FC<FirmwarePageProps> = ({ onLoadElf, onOpenSettings }) => {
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
      // Only update the isElfLoaded state, handleLoadElf already calls espService.setElf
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
  const choose = deviceInfo.hardware ? 'choose a version' : 'choose your hardware and a version';
  const steps = [
    !deviceInfo.connected && 'connect your remote',
    !selectedFirmware && choose,
  ].filter(Boolean);
  const missing = !hasWebSerial
    ? 'This browser cannot flash. Use Chrome or Edge on a computer.'
    : steps.length > 0 && `First ${steps.join(', and ')}.`;

  return (
    <>
      {/* Stays mounted while it is hidden, so that the choice is still there after a flash */}
      <div hidden={status !== 'idle'}>
        <FirmwareSelector onSelectFirmware={handleSelectFirmware} deviceInfo={deviceInfo} />
      </div>

      {status === 'idle' && (
        <section className="mt-6 space-y-4 border-t border-line pt-6">
          <h2 className="text-2xl">Flash it</h2>
          <div className="space-y-3">
            <label className="flex w-fit cursor-pointer items-start gap-3">
              <input
                type="checkbox"
                checked={eraseFlash}
                onChange={(e) => setEraseFlash(e.target.checked)}
                aria-describedby="erase-help"
                className="mt-1 h-4 w-4 flex-shrink-0"
              />
              <span className="font-medium">Erase everything on the remote first</span>
            </label>
            <div id="erase-help" className="pl-7">
              {eraseFlash ? (
                <Notice tone="warn" title="This cannot be undone">
                  <p>
                    It deletes all settings, paired boards, calibration, Wi-Fi details, high scores
                    and your own games. To keep the settings,{' '}
                    <button type="button" onClick={onOpenSettings} className="link">
                      save a backup
                    </button>{' '}
                    before you flash.
                  </p>
                </Notice>
              ) : (
                <p className="max-w-prose text-sm text-dim">
                  Leave this off for an update. Settings and paired boards stay. The games are
                  replaced by those of the package.
                </p>
              )}
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <button
              type="button"
              onClick={handleFlash}
              disabled={!!missing}
              aria-describedby={missing ? 'flash-missing' : undefined}
              className="btn btn-primary min-h-12 max-w-full px-6 text-base"
            >
              <Zap aria-hidden className="h-4 w-4 flex-shrink-0" />
              <span className="min-w-0 break-words">
                {eraseFlash ? 'Erase and flash' : 'Flash'} {firmwareName}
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
        <section className="space-y-5">
          <h2 className="text-2xl">Flashing {firmwareName}</h2>
          <FlashProgress progress={flashProgress} />
        </section>
      )}

      {status === 'complete' && (
        <section role="status" className="max-w-prose space-y-4 leading-relaxed">
          <h2 className="flex items-center gap-3 text-2xl">
            <CheckCircle aria-hidden className="h-6 w-6 flex-shrink-0 text-ok" />
            Done. {firmwareName} is on your remote
          </h2>
          <p>
            The remote restarts by itself. You can unplug it now, or connect again to change its
            settings.
          </p>
          <ul className="list-disc space-y-2 pl-5 marker:text-dim">
            <li>
              <strong>New or erased?</strong> Calibrate the stick and pair your board. The{' '}
              <a href={QUICK_START_URL} target="_blank" rel="noopener noreferrer" className="link">
                quick start guide
              </a>{' '}
              shows how.
            </li>
            <li>
              <strong>Still on the old version?</strong> Then the remote was updated over Wi-Fi
              before and keeps starting that copy. Connect, save a settings backup, and flash again
              with the erase option.
            </li>
          </ul>
          <button type="button" onClick={handleStartAgain} className="btn">
            Flash again
          </button>
        </section>
      )}

      {status === 'error' && (
        <section role="alert" className="max-w-prose space-y-4 leading-relaxed">
          <h2 className="flex items-center gap-3 text-2xl">
            <AlertTriangle aria-hidden className="h-6 w-6 flex-shrink-0 text-bad" />
            Flashing did not finish
          </h2>
          <p className="break-words font-mono text-sm text-bad">{flashProgress.error}</p>
          <p>
            The remote may not start now, but you can flash it again. The loader inside its chip
            cannot be erased.
          </p>
          <ol className="list-decimal space-y-2 pl-5 marker:text-dim">
            <li>Unplug the remote and plug it in again. Use another cable if you have one.</li>
            <li>Start over and connect. Your firmware is still chosen.</li>
            <li>If it fails again, save the log in the console and ask on Discord.</li>
          </ol>
          <button type="button" onClick={handleStartAgain} className="btn btn-primary">
            Start over
          </button>
        </section>
      )}
    </>
  );
};

export default FirmwarePage;
