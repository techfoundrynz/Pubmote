import React, { useEffect } from 'react';
import { X, CheckCircle, AlertCircle, Info } from 'lucide-react';

export type ToastType = 'success' | 'error' | 'info';

export interface ToastProps {
  id: string;
  message: string;
  type: ToastType;
  onDismiss: (id: string) => void;
  duration?: number;
}

const ICONS = {
  success: <CheckCircle className="h-5 w-5 text-ok" />,
  error: <AlertCircle className="h-5 w-5 text-bad" />,
  info: <Info className="h-5 w-5 text-accent" />,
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

  return (
    <div
      role={type === 'error' ? 'alert' : 'status'}
      className="pointer-events-auto flex w-full items-start gap-3 rounded-lg border border-line bg-surface p-3 text-sm shadow-lg"
    >
      <span aria-hidden className="flex-shrink-0">
        {ICONS[type]}
      </span>
      <p className="min-w-0 flex-1 break-words">{message}</p>
      <button
        type="button"
        onClick={() => onDismiss(id)}
        aria-label="Dismiss"
        className="-m-1 flex-shrink-0 rounded p-1 text-dim hover:text-ink"
      >
        <X className="h-4 w-4" />
      </button>
    </div>
  );
};
