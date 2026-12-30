import { ReleaseType } from '../../types';
import { cn } from '../../utils/cn';

const LABELS = {
  [ReleaseType.Release]: 'Stable',
  [ReleaseType.Prerelease]: 'Prerelease',
  [ReleaseType.Nightly]: 'Nightly',
};

export function ReleaseBadge({ type }: { type: ReleaseType }) {
  return (
    <span
      className={cn(
        'inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-semibold tracking-wide',
        type === ReleaseType.Release && 'bg-ok-soft text-ok',
        type === ReleaseType.Prerelease && 'bg-warn-soft text-warn',
        type === ReleaseType.Nightly && 'bg-bad-soft text-bad',
      )}
    >
      {LABELS[type]}
    </span>
  );
}
