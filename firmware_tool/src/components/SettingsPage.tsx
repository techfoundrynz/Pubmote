import React from 'react';
import { Download, Eraser, Eye, EyeOff, RefreshCcw, Save, Upload } from 'lucide-react';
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
          let summary = 'No compatible settings found. Current device values were kept.';
          if (merged.restored)
            summary = `Loaded ${merged.restored} compatible settings. Review the values and press “Save to remote” to apply.`;
          if (merged.skipped.length)
            summary += ` Skipped unknown or incompatible fields: ${merged.skipped.join(', ')}.`;
          if (merged.newer)
            summary += ' This backup is from newer firmware, so some settings may not restore.';
          setRestoreSummary(summary);
        }
        if (save && !controller.signal.aborted) toast.success('Settings saved', 4000);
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
            <p id={`setting-${field.key}`} className="text-sm text-dim">
              None
            </p>
          );
        return (
          <div className="overflow-x-auto">
            <table id={`setting-${field.key}`} className="w-full text-sm">
              <thead>
                <tr>
                  {field.items.map((item) => (
                    <th key={item.key} className="pb-1 pr-4 text-left font-normal text-dim">
                      {item.label}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {rows.map((row, index) => (
                  <tr key={index}>
                    {field.items.map((item) => (
                      <td key={item.key} className="py-1 pr-4">
                        {listCell(item, row[item.key])}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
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
      case 'range':
        return (
          <input
            id={`setting-${field.key}`}
            type={field.color ? 'color' : 'number'}
            min={field.min}
            max={field.max}
            step={1}
            disabled={locked}
            value={
              field.color
                ? `#${Number(values[field.key]).toString(16).padStart(6, '0')}`
                : ((values[field.key] as number | string | undefined) ?? '')
            }
            onChange={(event) => {
              let value: string | number = event.target.value;
              if (field.color) value = parseInt(value.slice(1), 16);
              else if (value !== '') value = event.target.valueAsNumber;
              setValues((previous) => ({ ...previous, [field.key]: value }));
            }}
            aria-describedby={`help-${field.key}`}
            className={cn('field', field.color && 'h-10 w-20 p-1')}
          />
        );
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
              className={cn('field', field.secret && 'pr-11')}
            />
            {field.secret && (
              <button
                type="button"
                aria-label={visible[field.key] ? 'Hide password' : 'Show password'}
                className="absolute inset-y-0 right-0 flex items-center rounded-md px-3 text-dim hover:text-ink"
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

  if (!available)
    return (
      <div className="space-y-4">
        <h2 className="text-2xl">Settings</h2>
        <p className="max-w-prose leading-relaxed text-dim">
          {isFlashing(flashProgress)
            ? 'The settings come back when flashing has finished and you connect again.'
            : deviceInfo.connected && deviceInfo.hasFirmware === false
              ? 'This remote has no settings yet. Flash a firmware first.'
              : 'Connect your remote to see and change its settings, or to save a backup of them.'}
        </p>
      </div>
    );

  return (
    <div className="space-y-8">
      <div className="flex items-center justify-between">
        <h2 className="text-2xl">Settings</h2>
        <button
          type="button"
          onClick={() => void run()}
          disabled={disabled}
          title="Reload settings"
          aria-label="Reload settings"
          className="btn w-10 px-0"
        >
          <RefreshCcw aria-hidden className={cn('h-4 w-4', busy && 'animate-spin')} />
        </button>
      </div>
      {busy && !metadata && (
        <p role="status" className="text-sm text-dim">
          Loading settings…
        </p>
      )}
      {error && (
        <Notice tone="bad" title="That did not work" role="alert">
          <p className="break-words">{error}</p>
        </Notice>
      )}
      {metadata?.warning && (
        <Notice tone="warn" title="Check the input pins">
          <p>{metadata.warning}</p>
        </Notice>
      )}

      <div className="space-y-3">
        <div className="flex flex-wrap gap-3">
          <button
            type="button"
            disabled={disabled || !metadata}
            onClick={() => void run('backup')}
            className="btn"
          >
            <Download aria-hidden className="h-4 w-4" /> Save backup
          </button>
          <button
            type="button"
            disabled={disabled || !metadata}
            onClick={() => backupInput.current?.click()}
            className="btn"
          >
            <Upload aria-hidden className="h-4 w-4" /> Restore backup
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
        <p className="text-sm text-dim">
          A backup is a file with everything on this page, including your Wi-Fi password. Keep it
          private.
        </p>
        {restoreSummary && (
          <Notice tone="info" title="Backup opened" role="status">
            <p>{restoreSummary}</p>
          </Notice>
        )}
      </div>

      {groups.map((group) => (
        <section key={group} className="border-t border-line pt-6">
          <h3 className="mb-4 text-lg">{group}</h3>
          <div className="grid gap-x-6 gap-y-5 sm:grid-cols-2">
            {metadata?.fields
              .filter((field) => field.group === group)
              .map((field) => (
                <div
                  key={field.key}
                  className={cn('min-w-0', field.type === 'list' && 'sm:col-span-2')}
                >
                  <label
                    htmlFor={`setting-${field.key}`}
                    className="mb-1.5 block text-sm font-medium"
                  >
                    {field.label}
                  </label>
                  {renderField(field)}
                  <p id={`help-${field.key}`} className="mt-1.5 text-sm text-dim">
                    {field.description}
                  </p>
                </div>
              ))}
          </div>
        </section>
      ))}

      <section className="space-y-3 border-t border-line pt-6">
        <h3 className="text-lg">Factory reset</h3>
        <p className="max-w-prose text-sm text-dim">
          Sets everything on this page back to the start. The firmware stays.
        </p>
        <button
          type="button"
          disabled={disabled}
          className="btn btn-danger"
          onClick={() => setConfirmReset(true)}
        >
          <Eraser aria-hidden className="h-4 w-4" /> Factory reset
        </button>
        {confirmReset && (
          <Dialog
            title="Reset this remote?"
            message="This deletes its Wi-Fi details, paired boards, calibration and all other settings. It cannot be undone. A saved backup can bring them back."
            confirm="Reset remote"
            onConfirm={() => {
              setConfirmReset(false);
              void run('reset');
            }}
            onClose={() => setConfirmReset(false)}
          />
        )}
      </section>

      {metadata && (
        <div className="sticky bottom-0 -mx-1 flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-t border-line bg-page px-1 py-4">
          {validation && !validation.success ? (
            <p role="alert" className="min-w-0 flex-1 text-sm text-bad">
              {validation.error.issues.map((issue) => issue.message).join('. ')}
            </p>
          ) : (
            <p role="status" className="text-sm text-dim">
              {changed ? 'You have changes that are not saved.' : 'Everything is saved.'}
            </p>
          )}
          <button
            type="button"
            onClick={() => void run('save')}
            disabled={disabled || !changed || !validation?.success}
            className="btn btn-primary"
          >
            <Save aria-hidden className="h-4 w-4" /> Save to remote
          </button>
        </div>
      )}
    </div>
  );
};
export default SettingsPage;
