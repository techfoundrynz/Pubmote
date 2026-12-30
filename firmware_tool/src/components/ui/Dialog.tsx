import React from 'react';
import { AlertTriangle } from 'lucide-react';

interface DialogProps {
  onClose: () => void;
  title: string;
  message: string;
  /** Label of the destructive action button. Without it, the dialog only informs. */
  confirm?: string;
  onConfirm?: () => void;
}

export const Dialog: React.FC<DialogProps> = ({ onClose, title, message, confirm, onConfirm }) => {
  const ref = React.useRef<HTMLDialogElement>(null);
  const id = React.useId();

  React.useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  return (
    <dialog
      ref={ref}
      aria-labelledby={`${id}-title`}
      aria-describedby={`${id}-message`}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      className="!m-auto w-[calc(100%-2rem)] max-w-md rounded-2xl border border-line-strong bg-surface p-6 text-ink shadow-float backdrop:bg-black/65 backdrop:backdrop-blur-sm"
    >
      <div className="flex items-start gap-3.5">
        {confirm && (
          <div className="flex h-10 w-10 flex-shrink-0 items-center justify-center rounded-full bg-bad-soft text-bad">
            <AlertTriangle aria-hidden className="h-5 w-5" />
          </div>
        )}
        <div className="min-w-0 flex-1">
          <h2 id={`${id}-title`} className="text-base font-semibold text-ink">
            {title}
          </h2>
          <p id={`${id}-message`} className="mt-1.5 text-sm leading-relaxed text-dim">
            {message}
          </p>
        </div>
      </div>
      <div className="mt-6 flex flex-wrap justify-end gap-2.5">
        <button type="button" onClick={onClose} className="btn">
          {confirm ? 'Cancel' : 'Close'}
        </button>
        {confirm && (
          <button type="button" onClick={onConfirm} className="btn btn-danger-solid">
            {confirm}
          </button>
        )}
      </div>
    </dialog>
  );
};
