import React from 'react';

interface DialogProps {
  onClose: () => void;
  title: string;
  message: string;
  /** Label of the button for a step that cannot be undone. Without it, the dialog only informs. */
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
      className="!m-auto w-[calc(100%-2rem)] max-w-md rounded-lg border border-line bg-surface p-6 text-ink backdrop:bg-black/60"
    >
      <h2 id={`${id}-title`} className="text-lg">
        {title}
      </h2>
      <p id={`${id}-message`} className="mt-2 text-sm leading-relaxed text-dim">
        {message}
      </p>
      <div className="mt-6 flex flex-wrap justify-end gap-3">
        <button type="button" onClick={onClose} className="btn">
          {confirm ? 'Cancel' : 'Close'}
        </button>
        {confirm && (
          <button type="button" onClick={onConfirm} className="btn btn-danger">
            {confirm}
          </button>
        )}
      </div>
    </dialog>
  );
};
