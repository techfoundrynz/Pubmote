import React from 'react';
import { cn } from '../utils/cn';

interface FileInputProps {
  label: string;
  file: File | null;
  onChange: (file: File) => void;
  accept?: string;
}

/** One line to choose a file, or to drop it on. */
export function FileInput({ label, file, onChange, accept = '.bin' }: FileInputProps) {
  const inputRef = React.useRef<HTMLInputElement>(null);
  const [isDragging, setIsDragging] = React.useState(false);
  const [isInvalid, setIsInvalid] = React.useState(false);

  const choose = (chosen: File | undefined) => {
    if (!chosen) return;
    const valid = chosen.name.endsWith(accept);
    setIsInvalid(!valid);
    if (valid) onChange(chosen);
  };

  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        setIsDragging(true);
      }}
      onDragLeave={() => setIsDragging(false)}
      onDrop={(e) => {
        e.preventDefault();
        setIsDragging(false);
        choose(e.dataTransfer.files[0]);
      }}
      className={cn('flex items-center gap-4 rounded-md py-2.5', isDragging && 'bg-raised')}
    >
      <div className="min-w-0 flex-1 text-sm">
        <p className="font-medium">{label}</p>
        <p className={cn('break-all text-dim', isInvalid && 'text-bad')} role="status">
          {isInvalid ? `This must be a ${accept} file.` : (file?.name ?? 'No file')}
        </p>
      </div>
      <input
        ref={inputRef}
        type="file"
        accept={accept}
        aria-label={label}
        onChange={(e) => {
          choose(e.target.files?.[0]);
          // So that the same file can be chosen again
          e.target.value = '';
        }}
        className="hidden"
      />
      <button
        type="button"
        aria-label={`Choose file: ${label}`}
        onClick={() => inputRef.current?.click()}
        className="btn flex-shrink-0"
      >
        Choose file
      </button>
    </div>
  );
}
