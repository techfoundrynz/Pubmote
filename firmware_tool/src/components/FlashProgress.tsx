import { FlashProgress as FlashProgressType } from '../types';

const STATUS_TEXT: Partial<Record<FlashProgressType['status'], string>> = {
  connecting: 'Getting the remote ready…',
  erasing: 'Erasing the remote…',
  flashing: 'Writing firmware…',
  verifying: 'Checking what was written…',
};

export function FlashProgress({ progress }: { progress: FlashProgressType }) {
  const measured = progress.status === 'flashing' || progress.status === 'verifying';
  const text = progress.detail || STATUS_TEXT[progress.status];

  return (
    <div className="space-y-2">
      <div className="flex justify-between gap-4 text-sm font-medium">
        <span role="status">{text}</span>
        {measured && <span className="tabular-nums">{progress.progress}%</span>}
      </div>
      <div
        role="progressbar"
        aria-label="Flashing"
        aria-valuenow={measured ? progress.progress : undefined}
        className="h-2.5 overflow-hidden rounded-full bg-raised"
      >
        <div
          className={
            measured
              ? 'h-full rounded-full bg-accent transition-all duration-300'
              : 'sweep h-full rounded-full bg-accent'
          }
          style={measured ? { width: `${progress.progress}%` } : undefined}
        />
      </div>
      <p className="text-sm text-dim">
        Keep the cable connected and this page open. The console shows every step.
      </p>
    </div>
  );
}
