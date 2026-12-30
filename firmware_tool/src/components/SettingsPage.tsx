import React from 'react';
import {
  Download,
  Eraser,
  Eye,
  EyeOff,
  Loader2,
  RefreshCcw,
  Save,
  SlidersHorizontal,
  Upload,
} from 'lucide-react';
import useDeviceTools from '../hooks/useDeviceTools';
import { useToast } from '../context/ToastContext';
import { cn } from '../utils/cn';
import { Dialog } from './ui/Dialog';
import { Notice } from './ui/Notice';
import {
  parseSettings,
  requestSettingsJson,
  sameSettingValue,
  settingsResultSchema,
  settingsSaveCommands,
  settingsValuesSchema,
  type ListItemField,
  type ListValue,
  type SettingsField,
  type SettingsMetadata,
  type SettingsValues,
} from '../services/settingsProtocol';
import { createSettingsBackup, mergeSettingsBackup } from '../services/settingsBackup';
import { isFlashing } from '../utils/flash';

function listCell(item: ListItemField, value: string | number | undefined) {
  if (item.secret) return '••••••';
  if (item.type === 'integer')
    return item.options.find((option) => option.value === value)?.label ?? String(value);
  return String(value ?? '');
}

const SettingsPage: React.FC<unknown> = () => {
  const { deviceInfo, flashProgress, espService } = useDeviceTools();
  const { toast } = useToast();
  const [metadata, setMetadata] = React.useState<SettingsMetadata | null>(null);
  const [values, setValues] = React.useState<SettingsValues>({});
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState('');
  const [confirmReset, setConfirmReset] = React.useState(false);
  const [visible, setVisible] = React.useState<Record<string, boolean>>({});
  const backupInput = React.useRef<HTMLInputElement | null>(null);
  const [restoreSummary, setRestoreSummary] = React.useState('');
  const active = React.useRef<AbortController | null>(null);
  const schema = React.useMemo(
    () => (metadata ? settingsValuesSchema(metadata) : null),
    [metadata],
  );
  const available =
    deviceInfo.connected && deviceInfo.hasFirmware !== false && flashProgress.status === 'idle';
  const disabled = !available || busy;

  const load = React.useCallback(
    async (signal: AbortSignal, updateForm = true) => {
      const loaded = parseSettings(
        await requestSettingsJson(espService, 'settings', 'settings', signal),
      );
      if (signal.aborted) return;
      if (updateForm) {
        setMetadata(loaded);
        setValues(loaded.values);
      }
      return loaded;
    },
    [espService],
  );

  const run = React.useCallback(
    async (operation: 'load' | 'save' | 'reset' | 'backup' | 'restore' = 'load', file?: File) => {
      if (!available || active.current) return;
      const controller = new AbortController();
      active.current = controller;
      setBusy(true);
      setError('');
      setRestoreSummary('');
      const save = operation === 'save';
      try {
        let backup: unknown;
        if (operation === 'restore') {
          if (!file || file.size > 65536)
            throw new Error('Choose a settings backup smaller than 64 KB.');
          backup = JSON.parse(await file.text());
          if (controller.signal.aborted) return;
        }
        if (operation === 'reset') {
          await espService.sendCommand('erase', true);
          if (controller.signal.aborted) return;
          setMetadata(null);
          setValues({});
          await new Promise<void>((resolve, reject) => {
            const abort = () => {
              clearTimeout(timer);
              reject(new Error('Settings request cancelled'));
            };
            const timer = setTimeout(() => {
              controller.signal.removeEventListener('abort', abort);
              resolve();
            }, 4000);
            controller.signal.addEventListener('abort', abort, { once: true });
            if (controller.signal.aborted) abort();
          });
        }
        if (save && metadata && schema) {
          const validated = schema.parse(values);
          const patch = Object.fromEntries(
            Object.entries(validated).filter(
              ([key, value]) => !sameSettingValue(value, metadata.values[key]),
            ),
          );
          for (const command of settingsSaveCommands(patch, metadata)) {
            const result = settingsResultSchema.parse(
              await requestSettingsJson(espService, command, 'settings_result', controller.signal),
            );
            if (!result.ok) throw new Error(result.error || 'Device rejected settings');
          }
        }
        const loaded = await load(
          controller.signal,
          operation !== 'backup' && operation !== 'restore',
        );
        if (!loaded || controller.signal.aborted) return;
        if (operation === 'backup') {
          const blob = new Blob([createSettingsBackup(loaded, deviceInfo.version)], {
            type: 'application/json',
          });
          const url = URL.createObjectURL(blob);
          const link = document.createElement('a');
          link.href = url;
          link.download = `pubmote-settings-${new Date().toISOString().slice(0, 10)}.json`;
          link.click();
          setTimeout(() => URL.revokeObjectURL(url), 0);
        }
        if (operation === 'restore') {
          const merged = mergeSettingsBackup(loaded, backup);
          setMetadata(loaded);
          setValues(merged.values);
          let summary = 'No compatible settings found. Current remote values were kept.';
          if (merged.restored)
            summary = `Loaded ${merged.restored} compatible settings. Review the values below and click “Save to remote” to apply.`;
          if (merged.skipped.length)
            summary += ` Skipped unknown or incompatible fields: ${merged.skipped.join(', ')}.`;
          if (merged.newer)
            summary += ' This backup is from newer firmware, so some settings may not restore.';
          setRestoreSummary(summary);
        }
        if (save && !controller.signal.aborted) toast.success('Settings saved to remote', 4000);
      } catch (failure) {
        if (!controller.signal.aborted) {
          const message = failure instanceof Error ? failure.message : 'Unable to load settings';
          setError(message);
          // A failed save can leave some values applied, so force a reload.
          if (save) {
            setMetadata(null);
            try {
              await load(controller.signal);
            } catch {
              /* Keep the original error visible. */
            }
          } else if (operation !== 'restore' && operation !== 'backup') setMetadata(null);
        }
      } finally {
        if (active.current === controller) {
          active.current = null;
          setBusy(false);
        }
      }
    },
    [available, deviceInfo.version, espService, load, metadata, schema, toast, values],
  );

  React.useEffect(() => {
    setMetadata(null);
    setValues({});
    setVisible({});
    setRestoreSummary('');
    setError('');
    if (available) void run();
    return () => {
      active.current?.abort();
      active.current = null;
      setBusy(false);
    };
    // Fetch on connection/flash transitions, not on every form edit.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [available, espService]);

  const renderField = (field: SettingsField) => {
    const locked = disabled || field.readOnly;
    switch (field.type) {
      case 'list': {
        const rows = (values[field.key] as ListValue | undefined) ?? [];
        if (!rows.length)
          return (
            <p
              id={`setting-${field.key}`}
              className="rounded-lg border border-line bg-inset px-3 py-2.5 text-xs text-dim"
            >
              None configured
            </p>
          );
        return (
          <div id={`setting-${field.key}`}>
            {/* Desktop table */}
            <div className="hidden overflow-x-auto rounded-lg border border-line bg-inset sm:block">
              <table className="w-full text-xs">
                <thead>
                  <tr className="border-b border-line text-left text-[11px] font-medium text-muted">
                    {field.items.map((item) => (
                      <th key={item.key} className="px-3 py-2 font-medium">
                        {item.label}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody className="divide-y divide-line">
                  {rows.map((row, index) => (
                    <tr key={index}>
                      {field.items.map((item) => (
                        <td
                          key={item.key}
                          className={cn(
                            'px-3 py-2 text-ink',
                            item.key.includes('mac') && 'font-mono tabular-nums',
                          )}
                        >
                          {listCell(item, row[item.key])}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            {/* Mobile stacked cards so nothing clips horizontally */}
            <div className="space-y-2 sm:hidden">
              {rows.map((row, index) => (
                <dl
                  key={index}
                  className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-line bg-inset p-3 text-xs"
                >
                  {field.items.map((item) => (
                    <div key={item.key} className="min-w-0">
                      <dt className="text-[11px] text-muted">{item.label}</dt>
                      <dd
                        className={cn(
                          'mt-0.5 break-all font-medium text-ink',
                          item.key.includes('mac') && 'font-mono text-[11px]',
                        )}
                      >
                        {listCell(item, row[item.key])}
                      </dd>
                    </div>
                  ))}
                </dl>
              ))}
            </div>
          </div>
        );
      }
      case 'integer':
        return (
          <select
            id={`setting-${field.key}`}
            aria-describedby={`help-${field.key}`}
            disabled={locked}
            value={String(values[field.key])}
            onChange={(event) =>
              setValues((previous) => ({
                ...previous,
                [field.key]: Number(event.target.value),
              }))
            }
            className="field"
          >
            {field.options.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        );
      case 'range': {
        if (field.color) {
          const hex = `#${Number(values[field.key] ?? 0)
            .toString(16)
            .padStart(6, '0')}`;
          return (
            <div className="flex items-center gap-2.5">
              <input
                id={`setting-${field.key}`}
                type="color"
                disabled={locked}
                value={hex}
                onChange={(event) =>
                  setValues((previous) => ({
                    ...previous,
                    [field.key]: parseInt(event.target.value.slice(1), 16),
                  }))
                }
                aria-describedby={`help-${field.key}`}
                className="h-10 w-14 cursor-pointer rounded-lg border border-line-strong bg-inset p-1 disabled:cursor-not-allowed disabled:opacity-60"
              />
              <span className="rounded-md border border-line bg-inset px-2.5 py-1.5 font-mono text-xs uppercase text-dim">
                {hex}
              </span>
            </div>
          );
        }
        return (
          <input
            id={`setting-${field.key}`}
            type="number"
            min={field.min}
            max={field.max}
            step={1}
            disabled={locked}
            value={(values[field.key] as number | string | undefined) ?? ''}
            onChange={(event) => {
              let value: string | number = event.target.value;
              if (value !== '') value = event.target.valueAsNumber;
              setValues((previous) => ({ ...previous, [field.key]: value }));
            }}
            aria-describedby={`help-${field.key}`}
            className="field tabular-nums"
          />
        );
      }
      case 'string':
        return (
          <div className="relative">
            <input
              id={`setting-${field.key}`}
              type={field.secret && !visible[field.key] ? 'password' : 'text'}
              autoComplete="off"
              disabled={locked}
              value={(values[field.key] as string | undefined) ?? ''}
              onChange={(event) =>
                setValues((previous) => ({
                  ...previous,
                  [field.key]: event.target.value,
                }))
              }
              aria-describedby={`help-${field.key}`}
              className={cn('field', field.secret && 'pr-10')}
            />
            {field.secret && (
              <button
                type="button"
                aria-label={visible[field.key] ? 'Hide password' : 'Show password'}
                className="absolute inset-y-0 right-0 flex items-center rounded-r-lg px-3 text-dim transition-colors hover:text-ink"
                onClick={() =>
                  setVisible((previous) => ({
                    ...previous,
                    [field.key]: !previous[field.key],
                  }))
                }
              >
                {visible[field.key] ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
              </button>
            )}
          </div>
        );
    }
  };

  const validation = schema?.safeParse(values);
  const changed = metadata?.fields.some(
    (field) => !sameSettingValue(values[field.key], metadata.values[field.key]),
  );
  const groups = [...new Set(metadata?.fields.map((field) => field.group) || [])];

  if (!available) {
    return (
      <div className="card flex flex-col items-center justify-center px-6 py-12 text-center">
        <div className="flex h-11 w-11 items-center justify-center rounded-full bg-raised text-dim">
          <SlidersHorizontal aria-hidden className="h-5 w-5" />
        </div>
        <h2 className="mt-3 text-base font-semibold text-ink">Remote settings</h2>
        <p className="mt-1 max-w-sm text-xs leading-relaxed text-dim">
          {isFlashing(flashProgress)
            ? 'Settings will be available once flashing finishes and you reconnect.'
            : deviceInfo.connected && deviceInfo.hasFirmware === false
              ? 'This remote has no firmware installed yet. Flash a release first to configure settings.'
              : 'Connect your remote over USB to view, edit, or back up its settings.'}
        </p>
      </div>
    );
  }

  return (
    <div className="card overflow-clip">
      <div className="space-y-6 p-5 sm:p-6">
        {/* Header + backup/reload toolbar */}
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-lg font-semibold text-ink">Remote settings</h2>
            <p className="mt-0.5 text-xs text-dim">
              Backups include Wi-Fi credentials — store them privately.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={disabled || !metadata}
              onClick={() => void run('backup')}
              className="btn btn-sm"
            >
              <Download aria-hidden className="h-3.5 w-3.5" />
              <span>Save backup</span>
            </button>
            <button
              type="button"
              disabled={disabled || !metadata}
              onClick={() => backupInput.current?.click()}
              className="btn btn-sm"
            >
              <Upload aria-hidden className="h-3.5 w-3.5" />
              <span>Restore</span>
            </button>
            <button
              type="button"
              onClick={() => void run()}
              disabled={disabled}
              title="Reload settings from remote"
              aria-label="Reload settings from remote"
              className="btn btn-sm h-8 w-8 px-0"
            >
              <RefreshCcw aria-hidden className={cn('h-3.5 w-3.5', busy && 'animate-spin')} />
            </button>
            <input
              ref={backupInput}
              type="file"
              accept=".json,application/json"
              className="hidden"
              aria-label="Choose settings backup"
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = '';
                if (file) void run('restore', file);
              }}
            />
          </div>
        </div>

        {busy && !metadata && (
          <div role="status" className="flex items-center gap-2 py-6 text-sm text-dim">
            <Loader2 aria-hidden className="h-4 w-4 animate-spin text-accent-text" />
            <span>Reading settings from remote…</span>
          </div>
        )}

        {error && (
          <Notice tone="bad" title="Settings error" role="alert">
            <p className="break-words">{error}</p>
          </Notice>
        )}

        {metadata?.warning && (
          <Notice tone="warn" title="Check your input pins">
            <p>{metadata.warning}</p>
          </Notice>
        )}

        {restoreSummary && (
          <Notice tone="info" title="Backup loaded" role="status">
            <p>{restoreSummary}</p>
          </Notice>
        )}

        {/* Settings groups */}
        {groups.map((group) => (
          <section key={group} className="border-t border-line pt-5">
            <h3 className="mb-3.5 text-sm font-semibold text-ink">{group}</h3>
            <div className="grid gap-x-5 gap-y-4 sm:grid-cols-2">
              {metadata?.fields
                .filter((field) => field.group === group)
                .map((field) => (
                  <div
                    key={field.key}
                    className={cn('min-w-0', field.type === 'list' && 'sm:col-span-2')}
                  >
                    <label
                      htmlFor={`setting-${field.key}`}
                      className="mb-1.5 block text-xs font-medium text-ink"
                    >
                      {field.label}
                    </label>
                    {renderField(field)}
                    {field.description && (
                      <p id={`help-${field.key}`} className="mt-1 text-xs leading-relaxed text-dim">
                        {field.description}
                      </p>
                    )}
                  </div>
                ))}
            </div>
          </section>
        ))}

        {/* Factory reset danger zone */}
        <section className="rounded-xl border border-bad/25 bg-bad-soft/45 p-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="min-w-0 flex-1">
              <h3 className="text-sm font-semibold text-ink">Factory reset</h3>
              <p className="mt-0.5 text-xs text-dim">
                Resets all settings to defaults. Installed firmware is not removed.
              </p>
            </div>
            <button
              type="button"
              disabled={disabled}
              className="btn btn-danger btn-sm"
              onClick={() => setConfirmReset(true)}
            >
              <Eraser aria-hidden className="h-3.5 w-3.5" />
              <span>Factory reset</span>
            </button>
          </div>

          {confirmReset && (
            <Dialog
              title="Reset remote settings?"
              message="This deletes Wi-Fi details, paired boards, joystick calibration, and all other settings. It cannot be undone, though a saved backup can restore them."
              confirm="Reset remote"
              onConfirm={() => {
                setConfirmReset(false);
                void run('reset');
              }}
              onClose={() => setConfirmReset(false)}
            />
          )}
        </section>
      </div>

      {/* Sticky save bar */}
      {metadata && (
        <div className="sticky bottom-0 z-10 flex flex-wrap items-center justify-between gap-3 border-t border-line bg-surface/95 px-5 py-3.5 backdrop-blur-sm sm:px-6">
          {validation && !validation.success ? (
            <p role="alert" className="min-w-0 flex-1 text-xs font-medium text-bad">
              {validation.error.issues.map((issue) => issue.message).join('. ')}
            </p>
          ) : (
            <p role="status" className="flex items-center gap-2 text-xs text-dim">
              <span
                aria-hidden
                className={cn('h-2 w-2 rounded-full', changed ? 'bg-warn' : 'bg-ok')}
              />
              <span>{changed ? 'Unsaved changes' : 'All changes saved'}</span>
            </p>
          )}
          <button
            type="button"
            onClick={() => void run('save')}
            disabled={disabled || !changed || !validation?.success}
            className="btn btn-primary btn-sm px-4"
          >
            <Save aria-hidden className="h-3.5 w-3.5" />
            <span>Save to remote</span>
          </button>
        </div>
      )}
    </div>
  );
};
export default SettingsPage;
