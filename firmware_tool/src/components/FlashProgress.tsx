import { Loader2 } from 'lucide-react';
import { FlashProgress as FlashProgressType } from '../types';

const STATUS_TEXT: Partial<Record<FlashProgressType['status'], string>> = {
  connecting: 'Entering bootloader mode…',
  erasing: 'Erasing flash memory…',
  flashing: 'Writing firmware…',
  verifying: 'Verifying flash…',
};

export function FlashProgress({
  progress,
  note = 'Keep the USB cable plugged in and leave this tab open until flashing finishes.',
}: {
  progress: FlashProgressType;
  note?: string;
}) {
  const measured = progress.status === 'flashing' || progress.status === 'verifying';
  const text = progress.detail || STATUS_TEXT[progress.status];
  const isErasing = progress.status === 'erasing';

  return (
    <div className="space-y-4">
      <div className="flex items-end justify-between gap-4">
        <div className="flex items-center gap-2 text-sm font-medium text-ink">
          <Loader2 aria-hidden className="h-4 w-4 animate-spin text-accent-text" />
          <span role="status">{text}</span>
        </div>
        {measured && (
          <span className="text-3xl font-semibold leading-none tabular-nums text-ink">
            {progress.progress}%
          </span>
        )}
      </div>

      <div
        role="progressbar"
        aria-label="Flashing progress"
        aria-valuenow={measured ? progress.progress : undefined}
        className="h-3 overflow-hidden rounded-full bg-raised"
      >
        <div
          className={
            measured
              ? 'h-full rounded-full bg-accent transition-all duration-300'
              : `sweep h-full rounded-full ${isErasing ? 'bg-warn' : 'bg-accent'}`
          }
          style={measured ? { width: `${progress.progress}%` } : undefined}
        />
      </div>

      <p className="text-sm leading-relaxed text-dim">{note}</p>
    </div>
  );
}
