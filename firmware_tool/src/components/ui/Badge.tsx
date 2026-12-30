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
        'rounded border border-current px-1.5 py-0.5 text-xs font-medium',
        type === ReleaseType.Release && 'text-ok',
        type === ReleaseType.Prerelease && 'text-warn',
        type === ReleaseType.Nightly && 'text-bad',
      )}
    >
      {LABELS[type]}
    </span>
  );
}
