import React, { useEffect, useRef, useState } from 'react';
import { Download, Send, Trash2, Upload } from 'lucide-react';
import { DeviceInfoData } from '../types';
import { LogEntry, TerminalService } from '../services/terminal';
import { cn } from '../utils/cn';

const LOG_TYPES: Array<{ value: LogEntry['type']; label: string; mark: string; color: string }> = [
  { value: 'info', label: 'Info', mark: '·', color: '' },
  { value: 'success', label: 'Success', mark: '✓', color: 'text-ok' },
  { value: 'error', label: 'Errors', mark: '✕', color: 'text-bad' },
];

interface Props {
  terminal: TerminalService;
  onSendCommand: (command: string) => void;
  /** The page of the console is open. Hidden elements forget their scroll position. */
  visible: boolean;
  disabled: boolean;
  deviceInfo: DeviceInfoData;
  onLoadElf: (file: File) => Promise<void>;
  onDownloadElf: () => Promise<void>;
  isElfLoaded: boolean;
  getCompletions: (prefix: string) => Promise<string[]>;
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
}: Props) {
  const [command, setCommand] = React.useState('');
  const [suggestion, setSuggestion] = React.useState<string | null>(null);
  const commandBuffer = React.useRef<string[]>([]);
  const commandBufferIndex = React.useRef<number>(0);
  const [logs, setLogs] = React.useState<LogEntry[]>([]);
  const [searchQuery, setSearchQuery] = React.useState('');
  const [autoScroll, setAutoScroll] = React.useState(true);
  const [enabledLogTypes, setEnabledLogTypes] = React.useState(LOG_TYPES.map(({ value }) => value));
  const terminalRef = useRef<HTMLDivElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    // Subscribe to terminal data
    const dataHandler = (data: LogEntry | null) => {
      if (data === null) {
        setLogs([]);
      } else {
        if (data) {
          setLogs((prev) => [...prev, data]);
        }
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
  }, [logs, autoScroll, visible]);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (command.trim()) {
      const finalCommand = command.trim();
      commandBuffer.current.push(finalCommand);
      commandBufferIndex.current = commandBuffer.current.length; // Reset index to the end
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
      onLoadElf(e.target.files[0]);
    }
    // Reset input so same file can be selected again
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

  // Debounce ref
  const debounceTimer = useRef<ReturnType<typeof setTimeout>>();
  const [candidates, setCandidates] = useState<string[]>([]);
  const [candidateIndex, setCandidateIndex] = useState<number>(-1);

  const handleCommandChange = (val: string) => {
    setCommand(val);
    setSuggestion(null); // Clear old suggestion immediately

    // If we are just typing, reset candidates
    // Note: We might want to keep candidates if we are narrowing down?
    // For now simpler: fetch new candidates on every type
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
      }, 150); // 150ms debounce
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-2xl">Console</h2>
        <div className="flex gap-2">
          <button type="button" onClick={downloadLogs} className="btn">
            <Download aria-hidden className="h-4 w-4" />
            Save log
          </button>
          <button type="button" onClick={clearLogs} className="btn">
            <Trash2 aria-hidden className="h-4 w-4" />
            Clear
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-x-5 gap-y-3 text-sm">
        <input
          type="search"
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          placeholder="Search the log"
          aria-label="Search the log"
          className="field w-full sm:w-52"
        />
        {LOG_TYPES.map(({ value, label }) => (
          <label key={value} className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              checked={enabledLogTypes.includes(value)}
              onChange={() =>
                setEnabledLogTypes((types) =>
                  types.includes(value)
                    ? types.filter((type) => type !== value)
                    : [...types, value],
                )
              }
            />
            {label}
          </label>
        ))}
        <label className="flex cursor-pointer items-center gap-2 sm:ml-auto">
          <input
            type="checkbox"
            checked={autoScroll}
            onChange={(e) => setAutoScroll(e.target.checked)}
          />
          Follow new lines
        </label>
      </div>

      <div
        ref={terminalRef}
        role="log"
        aria-label="Log of the remote"
        // Every line of a busy device would be read out
        aria-live="off"
        tabIndex={0}
        className="h-[55vh] min-h-64 space-y-1 overflow-y-auto rounded-md border border-line bg-surface p-3 font-mono text-[0.8125rem] leading-relaxed"
      >
        {filteredLogs.map((log, index) => {
          const type = LOG_TYPES.find(({ value }) => value === log.type);
          return (
            <div key={index} className="flex gap-2">
              <span className="hidden flex-shrink-0 text-dim sm:inline">{log.timestamp}</span>
              <span aria-hidden className={cn('w-3 flex-shrink-0 text-center', type?.color)}>
                {type?.mark}
              </span>
              <span className={cn('min-w-0 flex-1 whitespace-pre-wrap break-words', type?.color)}>
                {log.message}
              </span>
            </div>
          );
        })}
        {filteredLogs.length === 0 && (
          <p className="text-dim">
            {logs.length > 0
              ? 'No line matches the search and filters.'
              : disabled
                ? 'Connect your remote to see what it reports.'
                : 'Nothing yet.'}
          </p>
        )}
      </div>

      <form onSubmit={handleSubmit} className="flex gap-2">
        <div className="relative flex-1 rounded-md bg-surface">
          {/* Ghost input for suggestion */}
          <div className="absolute inset-0 overflow-hidden whitespace-pre border border-transparent px-3 py-2 font-mono text-sm pointer-events-none text-transparent">
            <span className="invisible">{command}</span>
            {suggestion &&
              command.trim().length > 0 &&
              (() => {
                const suffix = suggestion.slice(command.length);
                return <span className="text-dim">{suffix}</span>;
              })()}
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
                  commandBufferIndex.current = commandBuffer.current.length; // Reset to end
                  setCommand('');
                }
              } else if (e.key === 'Tab' && !e.shiftKey) {
                // Without a completion, Tab moves on as everywhere else
                if (candidates.length > 0) {
                  e.preventDefault();
                  // Cycle through candidates
                  const nextIndex = (candidateIndex + 1) % candidates.length;
                  setCandidateIndex(nextIndex);
                  const nextCommand = candidates[nextIndex] + ' ';

                  // Directly set command, bypassing handleCommandChange to preserve candidates
                  setCommand(nextCommand);
                  setSuggestion(null); // Clear ghost text as we are filling it in
                } else if (suggestion && command.trim().length > 0) {
                  // Fallback to old behavior if somehow candidates missing but suggestion present
                  e.preventDefault();
                  setCommand(suggestion + ' ');
                  setSuggestion(null);
                }
              }
            }}
            disabled={disabled}
            aria-label="Command for the remote"
            placeholder={disabled ? 'Connect to send commands' : 'Type a command, such as help'}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            className="field relative bg-transparent px-3 py-2 font-mono"
          />
        </div>
        <button type="submit" disabled={disabled || !command.trim()} className="btn btn-primary">
          <Send aria-hidden className="h-4 w-4" />
          Send
        </button>
      </form>
      <p className="text-sm text-dim">Tab completes a command. The arrow keys repeat older ones.</p>

      <section className="space-y-3 border-t border-line pt-6">
        <h3 className="text-lg">Reading a crash</h3>
        <p className="max-w-prose text-sm text-dim">
          {isElfLoaded
            ? 'Debug symbols are loaded. When a crash appears in the log, the console adds the places in the code.'
            : 'With the debug symbols of your firmware, the console can show where in the code a crash happened. Release versions load them by themselves.'}
        </p>
        <input
          type="file"
          ref={fileInputRef}
          onChange={handleFileSelect}
          accept=".elf"
          aria-label="Choose debug symbols"
          className="hidden"
        />
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            disabled={disabled}
            onClick={() => void onDownloadElf()}
            className="btn"
          >
            <Download aria-hidden className="h-4 w-4" />
            Load for this version
          </button>
          <button
            type="button"
            disabled={disabled}
            onClick={() => fileInputRef.current?.click()}
            className="btn"
          >
            <Upload aria-hidden className="h-4 w-4" />
            Choose .elf file
          </button>
        </div>
      </section>
    </div>
  );
}
