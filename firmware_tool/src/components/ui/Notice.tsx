import React from 'react';
import { AlertTriangle, CheckCircle2, Info } from 'lucide-react';
import { cn } from '../../utils/cn';

const TONES = {
  ok: {
    icon: CheckCircle2,
    box: 'border-ok/30 bg-ok-soft',
    iconColor: 'text-ok',
    titleColor: 'text-ok',
  },
  info: {
    icon: Info,
    box: 'border-accent-text/30 bg-accent-soft',
    iconColor: 'text-accent-text',
    titleColor: 'text-accent-text',
  },
  warn: {
    icon: AlertTriangle,
    box: 'border-warn/35 bg-warn-soft',
    iconColor: 'text-warn',
    titleColor: 'text-warn',
  },
  bad: {
    icon: AlertTriangle,
    box: 'border-bad/35 bg-bad-soft',
    iconColor: 'text-bad',
    titleColor: 'text-bad',
  },
};

interface NoticeProps {
  tone: keyof typeof TONES;
  title: string;
  role?: 'alert' | 'status';
  className?: string;
  children?: React.ReactNode;
}

/** Structured inline status/error callout: what happened and what to do next. */
export function Notice({ tone, title, role, className, children }: NoticeProps) {
  const { icon: Icon, box, iconColor, titleColor } = TONES[tone];
  return (
    <div
      role={role}
      className={cn('flex gap-3 rounded-lg border px-3.5 py-3 text-sm', box, className)}
    >
      <Icon aria-hidden className={cn('mt-0.5 h-4 w-4 flex-shrink-0', iconColor)} />
      <div className="min-w-0 flex-1 space-y-1.5 text-ink">
        <p className={cn('font-semibold leading-snug', titleColor)}>{title}</p>
        {children && (
          <div className="space-y-2 text-[13px] leading-relaxed text-ink/90">{children}</div>
        )}
      </div>
    </div>
  );
}
