import React, { useEffect } from 'react';
import { X, CheckCircle2, AlertCircle, Info } from 'lucide-react';
import { cn } from '../../utils/cn';

export type ToastType = 'success' | 'error' | 'info';

export interface ToastProps {
  id: string;
  message: string;
  type: ToastType;
  onDismiss: (id: string) => void;
  duration?: number;
}

const STYLES = {
  success: {
    icon: <CheckCircle2 className="h-4 w-4 text-ok" />,
    border: 'border-ok/35',
  },
  error: {
    icon: <AlertCircle className="h-4 w-4 text-bad" />,
    border: 'border-bad/35',
  },
  info: {
    icon: <Info className="h-4 w-4 text-accent-text" />,
    border: 'border-accent-text/35',
  },
};

export const Toast: React.FC<ToastProps> = ({
  id,
  message,
  type,
  onDismiss,
  // Errors need more time to read
  duration = type === 'error' ? 10000 : 4000,
}) => {
  useEffect(() => {
    if (duration === 0) return;

    const timer = setTimeout(() => {
      onDismiss(id);
    }, duration);

    return () => clearTimeout(timer);
  }, [id, duration, onDismiss]);

  const style = STYLES[type];

  return (
    <div
      role={type === 'error' ? 'alert' : 'status'}
      className={cn(
        'pointer-events-auto flex w-full items-start gap-3 rounded-xl border bg-surface px-3.5 py-3 text-sm shadow-float',
        style.border,
      )}
    >
      <span aria-hidden className="mt-0.5 flex-shrink-0">
        {style.icon}
      </span>
      <p className="min-w-0 flex-1 break-words leading-snug text-ink">{message}</p>
      <button
        type="button"
        onClick={() => onDismiss(id)}
        aria-label="Dismiss notification"
        className="-m-1 flex-shrink-0 rounded-md p-1 text-dim transition-colors hover:bg-raised hover:text-ink"
      >
        <X className="h-4 w-4" />
      </button>
    </div>
  );
};
