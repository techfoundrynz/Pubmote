import React, { useEffect, useRef, useState } from 'react';
import {
  ArrowDownToLine,
  Bug,
  Download,
  Maximize2,
  Minimize2,
  Search,
  Send,
  Terminal as TerminalIcon,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import { DeviceInfoData } from '../types';
import { LogEntry, TerminalService } from '../services/terminal';
import { cn } from '../utils/cn';

const LOG_TYPES: Array<{
  value: LogEntry['type'];
  label: string;
  mark: string;
  color: string;
  dot: string;
}> = [
  {
    value: 'info',
    label: 'Info',
    mark: '·',
    color: 'text-ink',
    dot: 'bg-accent-text',
  },
  {
    value: 'success',
    label: 'OK',
    mark: '✓',
    color: 'text-ok',
    dot: 'bg-ok',
  },
  {
    value: 'error',
    label: 'Errors',
    mark: '✕',
    color: 'text-bad',
    dot: 'bg-bad',
  },
];

interface Props {
  terminal: TerminalService;
  onSendCommand: (command: string) => void;
  /** Whether the console viewport is currently visible (for re-pinning scroll). */
  visible: boolean;
  disabled: boolean;
  deviceInfo: DeviceInfoData;
  onLoadElf: (file: File) => Promise<void>;
  onDownloadElf: () => Promise<void>;
  isElfLoaded: boolean;
  getCompletions: (prefix: string) => Promise<string[]>;
  expanded?: boolean;
  onToggleExpand?: () => void;
}

export function Terminal({
  terminal,
  onSendCommand,
  visible,
  disabled,
  deviceInfo,
  onLoadElf,
  onDownloadElf,
  isElfLoaded,
  getCompletions,
  expanded = false,
  onToggleExpand,
}: Props) {
  const [command, setCommand] = useState('');
  const [suggestion, setSuggestion] = useState<string | null>(null);
  const commandBuffer = useRef<string[]>([]);
  const commandBufferIndex = useRef<number>(0);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [searchQuery, setSearchQuery] = useState('');
  const [autoScroll, setAutoScroll] = useState(true);
  const [showElfPanel, setShowElfPanel] = useState(false);
  const [enabledLogTypes, setEnabledLogTypes] = useState(LOG_TYPES.map(({ value }) => value));
  const terminalRef = useRef<HTMLDivElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    // Hydrate any logs logged before mount and subscribe to new entries
    setLogs(terminal.getLogs());
    const dataHandler = (data: LogEntry | null) => {
      if (data === null) {
        setLogs([]);
      } else if (data) {
        setLogs((prev) => [...prev, data]);
      }
    };

    const remove = terminal.subscribe(dataHandler);
    return () => {
      remove();
    };
  }, [terminal]);

  useEffect(() => {
    if (autoScroll && terminalRef.current) {
      terminalRef.current.scrollTop = terminalRef.current.scrollHeight;
    }
  }, [logs, autoScroll, visible, expanded]);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (command.trim()) {
      const finalCommand = command.trim();
      commandBuffer.current.push(finalCommand);
      commandBufferIndex.current = commandBuffer.current.length;
      onSendCommand(finalCommand);
      handleCommandChange('');
    }
  };

  const clearLogs = () => {
    setLogs([]);
    terminal.clear();
  };

  const downloadLogs = () => {
    const deviceInfoText = deviceInfo.connected
      ? `Device Information:
- Chip Type: ${deviceInfo.chipId || 'N/A'}
- MAC Address: ${deviceInfo.macAddress || 'N/A'}
- Firmware Version: ${deviceInfo.version || 'N/A'}
- Firmware Variant: ${deviceInfo.variant || 'N/A'}

`
      : 'Device not connected\n\n';

    const logsText = logs
      .filter((log) => enabledLogTypes.includes(log.type))
      .map((log) => `[${log.timestamp}] ${log.type.toUpperCase()}: ${log.message}`)
      .join('\n');

    const fullText = deviceInfoText + 'Terminal Logs:\n' + logsText;

    const blob = new Blob([fullText], { type: 'text/plain' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `pubmote-${new Date().toISOString().slice(0, 19).replace(/[:]/g, '-')}.log`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  };

  const handleFileSelect = (e: React.ChangeEvent<HTMLInputElement>) => {
    if (e.target.files && e.target.files.length > 0) {
      void onLoadElf(e.target.files[0]);
    }
    if (fileInputRef.current) {
      fileInputRef.current.value = '';
    }
  };

  const filteredLogs = logs.filter((log) => {
    const matchesType = enabledLogTypes.includes(log.type);
    const matchesSearch = searchQuery
      ? log.message.toLowerCase().includes(searchQuery.toLowerCase())
      : true;
    return matchesType && matchesSearch;
  });

  const debounceTimer = useRef<ReturnType<typeof setTimeout>>();
  const [candidates, setCandidates] = useState<string[]>([]);
  const [candidateIndex, setCandidateIndex] = useState<number>(-1);

  const handleCommandChange = (val: string) => {
    setCommand(val);
    setSuggestion(null);
    setCandidates([]);
    setCandidateIndex(-1);

    if (debounceTimer.current) {
      clearTimeout(debounceTimer.current);
    }

    if (val.trim()) {
      debounceTimer.current = setTimeout(() => {
        getCompletions(val).then((completions) => {
          if (completions && completions.length > 0) {
            setCandidates(completions);
            const match = completions.find((c) => c.startsWith(val));
            if (match) setSuggestion(match);
          }
        });
      }, 150);
    }
  };

  return (
    <section aria-label="Serial console" className="card flex flex-col overflow-hidden">
      {/* Console header toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-2.5">
        <div className="flex items-center gap-2">
          <TerminalIcon aria-hidden className="h-4 w-4 text-dim" />
          <h2 className="text-sm font-semibold text-ink">Console</h2>
          {isElfLoaded && (
            <span
              className="inline-flex items-center gap-1 rounded-full bg-ok-soft px-2 py-0.5 text-[11px] font-medium text-ok"
              title="Debug symbols loaded for crash decoding"
            >
              <span className="h-1.5 w-1.5 rounded-full bg-ok" aria-hidden />
              ELF
            </span>
          )}
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setShowElfPanel((open) => !open)}
            aria-expanded={showElfPanel}
            title="Crash decoding debug symbols (.elf)"
            className={cn(
              'btn btn-ghost btn-sm gap-1.5 px-2 text-xs',
              showElfPanel && 'bg-raised text-ink',
            )}
          >
            <Bug aria-hidden className="h-3.5 w-3.5" />
            <span>Symbols</span>
          </button>
          <button
            type="button"
            onClick={downloadLogs}
            title="Save log file"
            aria-label="Save log file"
            className="btn btn-ghost btn-sm h-8 w-8 px-0"
          >
            <Download aria-hidden className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={clearLogs}
            title="Clear console"
            aria-label="Clear console"
            className="btn btn-ghost btn-sm h-8 w-8 px-0"
          >
            <Trash2 aria-hidden className="h-3.5 w-3.5" />
          </button>
          {onToggleExpand && (
            <button
              type="button"
              onClick={onToggleExpand}
              title={expanded ? 'Restore split view' : 'Expand console'}
              aria-label={expanded ? 'Restore split view' : 'Expand console'}
              className="btn btn-ghost btn-sm hidden h-8 w-8 px-0 lg:inline-flex"
            >
              {expanded ? (
                <Minimize2 aria-hidden className="h-3.5 w-3.5" />
              ) : (
                <Maximize2 aria-hidden className="h-3.5 w-3.5" />
              )}
            </button>
          )}
        </div>
      </div>

      {/* Collapsible ELF symbols panel */}
      {showElfPanel && (
        <div className="border-b border-line bg-inset px-4 py-3 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="max-w-prose text-dim">
              {isElfLoaded
                ? 'Debug symbols are loaded — crash backtraces in the log are decoded automatically.'
                : 'Load firmware debug symbols (.elf) to decode crash backtraces. Release builds fetch symbols automatically.'}
            </p>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                disabled={disabled}
                onClick={() => void onDownloadElf()}
                className="btn btn-sm"
              >
                <Download aria-hidden className="h-3.5 w-3.5" />
                Load for version
              </button>
              <button
                type="button"
                disabled={disabled}
                onClick={() => fileInputRef.current?.click()}
                className="btn btn-sm"
              >
                <Upload aria-hidden className="h-3.5 w-3.5" />
                Choose .elf
              </button>
            </div>
          </div>
          <input
            type="file"
            ref={fileInputRef}
            onChange={handleFileSelect}
            accept=".elf"
            aria-label="Choose debug symbols (.elf)"
            className="hidden"
          />
        </div>
      )}

      {/* Search + filter strip */}
      <div className="flex flex-wrap items-center gap-2 border-b border-line bg-inset/60 px-3 py-2">
        <div className="relative w-full sm:w-auto sm:min-w-[140px] sm:flex-1">
          <Search
            aria-hidden
            className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted"
          />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Filter logs…"
            aria-label="Search the log"
            className="h-8 w-full rounded-md border border-line-strong bg-surface pl-8 pr-7 text-xs text-ink placeholder:text-muted focus:border-accent-text focus:outline-none focus:ring-2 focus:ring-accent-text/20"
          />
          {searchQuery && (
            <button
              type="button"
              onClick={() => setSearchQuery('')}
              aria-label="Clear log filter"
              className="absolute right-1.5 top-1/2 -translate-y-1/2 rounded p-0.5 text-muted hover:text-ink"
            >
              <X className="h-3 w-3" />
            </button>
          )}
        </div>

        <div className="flex flex-1 items-center justify-between gap-1.5 sm:flex-initial">
          <div className="flex items-center gap-1" role="group" aria-label="Log level filters">
            {LOG_TYPES.map(({ value, label, dot }) => {
              const active = enabledLogTypes.includes(value);
              return (
                <button
                  key={value}
                  type="button"
                  aria-pressed={active}
                  onClick={() =>
                    setEnabledLogTypes((types) =>
                      types.includes(value)
                        ? types.filter((type) => type !== value)
                        : [...types, value],
                    )
                  }
                  className={cn(
                    'inline-flex h-7 items-center gap-1.5 rounded-md border px-2 text-[11px] font-medium transition-colors',
                    active
                      ? 'border-line-strong bg-surface text-ink shadow-sm'
                      : 'border-transparent bg-transparent text-muted hover:bg-raised hover:text-dim',
                  )}
                >
                  <span
                    aria-hidden
                    className={cn('h-1.5 w-1.5 rounded-full', active ? dot : 'bg-muted/40')}
                  />
                  <span>{label}</span>
                </button>
              );
            })}
          </div>

          <button
            type="button"
            aria-pressed={autoScroll}
            onClick={() => setAutoScroll((prev) => !prev)}
            title={autoScroll ? 'Auto-scroll enabled' : 'Auto-scroll paused'}
            className={cn(
              'inline-flex h-7 items-center gap-1 rounded-md border px-2 text-[11px] font-medium transition-colors',
              autoScroll
                ? 'border-accent-text/40 bg-accent-soft text-accent-text'
                : 'border-transparent bg-transparent text-muted hover:bg-raised hover:text-dim',
            )}
          >
            <ArrowDownToLine aria-hidden className="h-3 w-3" />
            <span>Follow</span>
          </button>
        </div>
      </div>

      {/* Log viewport */}
      <div
        ref={terminalRef}
        role="log"
        aria-label="Serial console output"
        aria-live="off"
        tabIndex={0}
        className={cn(
          'overflow-y-auto bg-terminal p-3 font-mono text-[12px] leading-[1.55]',
          expanded ? 'h-[60vh] min-h-[380px]' : 'h-[300px] lg:h-[310px] xl:h-[380px]',
        )}
      >
        {filteredLogs.length > 0 ? (
          <div className="space-y-0.5">
            {filteredLogs.map((log, index) => {
              const type = LOG_TYPES.find(({ value }) => value === log.type);
              return (
                <div key={index} className="flex gap-2 rounded px-1 py-0.5 hover:bg-raised/60">
                  <span className="hidden flex-shrink-0 select-none text-[11px] tabular-nums text-muted sm:inline">
                    {log.timestamp}
                  </span>
                  <span
                    aria-hidden
                    className={cn('w-3 flex-shrink-0 select-none text-center', type?.color)}
                  >
                    {type?.mark}
                  </span>
                  <span
                    className={cn('min-w-0 flex-1 whitespace-pre-wrap break-words', type?.color)}
                  >
                    {log.message}
                  </span>
                </div>
              );
            })}
          </div>
        ) : (
          <div className="flex h-full items-center justify-center text-center">
            <p className="max-w-xs text-xs text-muted">
              {logs.length > 0
                ? 'No log lines match your current search or filter.'
                : disabled
                  ? 'Connect a remote to view live serial output and run commands.'
                  : 'Waiting for output from the remote…'}
            </p>
          </div>
        )}
      </div>

      {/* Command input bar */}
      <form onSubmit={handleSubmit} className="border-t border-line bg-surface p-2.5">
        <div className="flex items-center gap-2">
          <div className="relative flex flex-1 items-center rounded-lg border border-line-strong bg-inset focus-within:border-accent-text focus-within:bg-surface focus-within:ring-2 focus-within:ring-accent-text/20">
            <span
              aria-hidden
              className="pointer-events-none select-none pl-2.5 font-mono text-xs font-semibold text-muted"
            >
              &gt;
            </span>
            {/* Ghost completion suffix */}
            <div className="pointer-events-none absolute inset-y-0 left-6 right-2 flex items-center overflow-hidden whitespace-pre font-mono text-xs text-transparent">
              <span className="invisible">{command}</span>
              {suggestion && command.trim().length > 0 && (
                <span className="text-muted">{suggestion.slice(command.length)}</span>
              )}
            </div>
            <input
              type="text"
              value={command}
              onChange={(e) => handleCommandChange(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'ArrowUp') {
                  e.preventDefault();
                  if (commandBufferIndex.current > 0) {
                    commandBufferIndex.current -= 1;
                    setCommand(commandBuffer.current[commandBufferIndex.current] || '');
                  }
                } else if (e.key === 'ArrowDown') {
                  e.preventDefault();
                  if (commandBufferIndex.current < commandBuffer.current.length - 1) {
                    commandBufferIndex.current += 1;
                    setCommand(commandBuffer.current[commandBufferIndex.current] || '');
                  } else {
                    commandBufferIndex.current = commandBuffer.current.length;
                    setCommand('');
                  }
                } else if (e.key === 'Tab' && !e.shiftKey) {
                  if (candidates.length > 0) {
                    e.preventDefault();
                    const nextIndex = (candidateIndex + 1) % candidates.length;
                    setCandidateIndex(nextIndex);
                    setCommand(candidates[nextIndex] + ' ');
                    setSuggestion(null);
                  } else if (suggestion && command.trim().length > 0) {
                    e.preventDefault();
                    setCommand(suggestion + ' ');
                    setSuggestion(null);
                  }
                }
              }}
              disabled={disabled}
              aria-label="Send command to remote"
              placeholder={disabled ? 'Connect to run commands' : 'Type command (e.g. help)'}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              className="h-9 w-full bg-transparent px-2 font-mono text-xs text-ink placeholder:text-muted focus:outline-none disabled:cursor-not-allowed disabled:opacity-60"
            />
          </div>
          <button
            type="submit"
            disabled={disabled || !command.trim()}
            className="btn btn-primary btn-sm h-9 px-3"
          >
            <Send aria-hidden className="h-3.5 w-3.5" />
            <span>Send</span>
          </button>
        </div>
        {!disabled && (
          <p className="mt-1.5 px-1 text-[11px] text-muted">
            Press{' '}
            <kbd className="rounded border border-line bg-inset px-1 font-mono text-[10px]">
              Tab
            </kbd>{' '}
            to autocomplete ·{' '}
            <kbd className="rounded border border-line bg-inset px-1 font-mono text-[10px]">↑</kbd>
            <kbd className="ml-0.5 rounded border border-line bg-inset px-1 font-mono text-[10px]">
              ↓
            </kbd>{' '}
            for history
          </p>
        )}
      </form>
    </section>
  );
}
