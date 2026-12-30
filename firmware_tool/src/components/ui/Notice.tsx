import React from 'react';
import { AlertTriangle, CheckCircle, Info } from 'lucide-react';
import { cn } from '../../utils/cn';

const TONES = {
  ok: { icon: CheckCircle, color: 'text-ok' },
  info: { icon: Info, color: 'text-accent' },
  warn: { icon: AlertTriangle, color: 'text-warn' },
  bad: { icon: AlertTriangle, color: 'text-bad' },
};

interface NoticeProps {
  tone: keyof typeof TONES;
  title: string;
  role?: 'alert' | 'status';
  children?: React.ReactNode;
}

/** What happened, and below it what to do now. */
export function Notice({ tone, title, role, children }: NoticeProps) {
  const { icon: Icon, color } = TONES[tone];
  return (
    <div
      role={role}
      className={cn('flex gap-3 border-l-2 border-current py-0.5 pl-3 text-sm', color)}
    >
      <Icon aria-hidden className="mt-0.5 h-4 w-4 flex-shrink-0" />
      <div className="min-w-0 space-y-2 text-ink">
        <p className="font-semibold">{title}</p>
        {children}
      </div>
    </div>
  );
}
