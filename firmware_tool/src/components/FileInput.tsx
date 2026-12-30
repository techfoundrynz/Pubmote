import React from 'react';
import { CheckCircle2, FileArchive, FileCode2, Upload } from 'lucide-react';
import { cn } from '../utils/cn';

interface FileInputProps {
  label: string;
  file: File | null;
  onChange: (file: File) => void;
  accept?: string;
  /** Prominent dropzone style for complete ZIP packages. */
  featured?: boolean;
}

/** File picker row (or featured dropzone) supporting click and drag-and-drop. */
export function FileInput({
  label,
  file,
  onChange,
  accept = '.bin',
  featured = false,
}: FileInputProps) {
  const inputRef = React.useRef<HTMLInputElement>(null);
  const [isDragging, setIsDragging] = React.useState(false);
  const [isInvalid, setIsInvalid] = React.useState(false);

  const choose = (chosen: File | undefined) => {
    if (!chosen) return;
    const valid = chosen.name.toLowerCase().endsWith(accept.toLowerCase());
    setIsInvalid(!valid);
    if (valid) onChange(chosen);
  };

  const dropHandlers = {
    onDragOver: (e: React.DragEvent) => {
      e.preventDefault();
      setIsDragging(true);
    },
    onDragLeave: () => setIsDragging(false),
    onDrop: (e: React.DragEvent) => {
      e.preventDefault();
      setIsDragging(false);
      choose(e.dataTransfer.files[0]);
    },
  };

  if (featured) {
    return (
      <div
        {...dropHandlers}
        className={cn(
          'flex flex-col items-center justify-center rounded-xl border border-dashed px-4 py-6 text-center transition-colors',
          isDragging
            ? 'border-accent-text bg-accent-soft'
            : file
              ? 'border-ok/45 bg-ok-soft/60'
              : 'border-line-strong bg-inset hover:border-control',
        )}
      >
        <input
          ref={inputRef}
          type="file"
          accept={accept}
          aria-label={label}
          onChange={(e) => {
            choose(e.target.files?.[0]);
            e.target.value = '';
          }}
          className="hidden"
        />
        {file ? (
          <CheckCircle2 aria-hidden className="h-7 w-7 text-ok" />
        ) : (
          <FileArchive aria-hidden className="h-7 w-7 text-dim" />
        )}
        <p className="mt-2.5 text-sm font-medium text-ink">{label}</p>
        <p
          role="status"
          className={cn(
            'mt-1 max-w-full break-all text-xs',
            isInvalid ? 'font-medium text-bad' : file ? 'font-mono text-ink' : 'text-dim',
          )}
        >
          {isInvalid
            ? `Please choose a ${accept} file.`
            : (file?.name ?? 'Drop a release .zip here, or browse your computer')}
        </p>
        <button
          type="button"
          aria-label={`Choose file: ${label}`}
          onClick={() => inputRef.current?.click()}
          className="btn btn-sm mt-3.5"
        >
          <Upload aria-hidden className="h-3.5 w-3.5" />
          <span>{file ? 'Replace package' : 'Browse .zip'}</span>
        </button>
      </div>
    );
  }

  return (
    <div
      {...dropHandlers}
      className={cn(
        'flex items-center gap-3 rounded-lg px-3 py-2.5 transition-colors',
        isDragging ? 'bg-accent-soft' : 'hover:bg-inset/70',
      )}
    >
      <FileCode2
        aria-hidden
        className={cn('h-4 w-4 flex-shrink-0', file ? 'text-ok' : 'text-muted')}
      />
      <div className="min-w-0 flex-1 text-sm">
        <p className="text-xs font-medium text-ink">{label}</p>
        <p
          role="status"
          className={cn(
            'mt-0.5 break-all text-xs',
            isInvalid ? 'font-medium text-bad' : file ? 'font-mono text-ok' : 'text-muted',
          )}
        >
          {isInvalid ? `Must be a ${accept} file.` : (file?.name ?? 'Not selected')}
        </p>
      </div>
      <input
        ref={inputRef}
        type="file"
        accept={accept}
        aria-label={label}
        onChange={(e) => {
          choose(e.target.files?.[0]);
          e.target.value = '';
        }}
        className="hidden"
      />
      <button
        type="button"
        aria-label={`Choose file: ${label}`}
        onClick={() => inputRef.current?.click()}
        className="btn btn-sm flex-shrink-0"
      >
        {file ? 'Replace' : 'Choose'}
      </button>
    </div>
  );
}
