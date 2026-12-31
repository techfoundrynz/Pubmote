import React from 'react';
import { Bluetooth, Loader2, Usb } from 'lucide-react';
import {
  checkTarget,
  InstallError,
  installPackage,
  type InstallTarget,
} from '../services/packageInstaller';
import { VescClient } from '../services/vescClient';
import { hasWebBluetooth, openBluetooth, openUsb } from '../services/vescLink';
import { PackageError, type PreparedPackage, preparePackage } from '../services/vescPackage';
import type { ConnectionError } from '../types';
import { type BoardConnection, describeBoardError, hasWebSerial } from '../utils/connectionError';
import { FileInput } from './FileInput';
import { FlashProgress } from './FlashProgress';
import { Dialog } from './ui/Dialog';
import { Notice } from './ui/Notice';

/** Installs a downloaded package on the VESC Express, without VESC Tool. */
export function PackageInstaller({ onBusy }: { onBusy: (busy: boolean) => void }) {
  const [file, setFile] = React.useState<File | null>(null);
  const [pkg, setPkg] = React.useState<PreparedPackage | null>(null);
  const [step, setStep] = React.useState('');
  const [question, setQuestion] = React.useState<{
    target: InstallTarget;
    answer: (yes: boolean) => void;
  } | null>(null);
  /** In percent, from the first change on. */
  const [progress, setProgress] = React.useState<number | null>(null);
  const [problem, setProblem] = React.useState<ConnectionError | null>(null);
  const [done, setDone] = React.useState<{ hardware: string; started: boolean } | null>(null);
  const result = React.useRef<HTMLDivElement>(null);
  const attempt = React.useRef<AbortController | null>(null);
  React.useEffect(() => () => attempt.current?.abort(), []);

  const writing = progress !== null;
  React.useEffect(() => {
    if (!writing) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', warn);
    // A phone that goes to sleep can end the connection.
    const lock = navigator.wakeLock?.request('screen').catch(() => null);
    return () => {
      window.removeEventListener('beforeunload', warn);
      void lock?.then((screen) => screen?.release());
    };
  }, [writing]);

  const open = async (chosen: File) => {
    setFile(chosen);
    setPkg(null);
    setProblem(null);
    setDone(null);
    try {
      setPkg(await preparePackage(new Uint8Array(await chosen.arrayBuffer())));
    } catch (error) {
      if (!(error instanceof PackageError)) console.error('Failed to read the package:', error);
      setProblem({
        title: 'This file cannot be installed here',
        help: error instanceof PackageError ? error.message : 'It could not be read.',
      });
    }
  };

  const install = async (way: BoardConnection, prepared: PreparedPackage) => {
    const controller = new AbortController();
    const { signal } = controller;
    attempt.current = controller;
    let changed = false;
    setProblem(null);
    setDone(null);
    onBusy(true);
    setStep('Choose your VESC Express in the window of the browser…');
    try {
      const link = await (way === 'usb' ? openUsb : openBluetooth)(signal);
      try {
        const client = new VescClient(link, signal);
        setStep('Checking the board…');
        const target = await checkTarget(client, prepared.chip);
        const yes = await new Promise<boolean>((answer) => setQuestion({ target, answer }));
        setQuestion(null);
        if (!yes) return;
        setStep('Preparing the connection…');
        const started = await installPackage(client, target, prepared, (written, total) => {
          changed = true;
          setProgress(Math.floor((written / total) * 100));
        });
        setDone({ hardware: target.hardware, started });
      } finally {
        await link.close();
      }
    } catch (error) {
      if (signal.aborted) return;
      console.error('Failed to install the package:', error);
      const reason = error instanceof InstallError ? error.message : 'The connection was lost.';
      if (changed)
        setProblem({
          title: 'The package is not complete',
          help: `${reason} The old package is gone and the new one does not run yet. The VESC Express itself still works. Switch the board off and on, go close to it and install again, here or with VESC Tool.`,
        });
      else if (error instanceof InstallError)
        setProblem({ title: 'Nothing was changed', help: reason });
      else setProblem(describeBoardError(error, way));
    } finally {
      setStep('');
      setProgress(null);
      onBusy(false);
      // The controls that were used are gone or were disabled.
      result.current?.focus();
    }
  };

  if (!hasWebBluetooth && !hasWebSerial) return null;

  const label = pkg && `${pkg.name} ${pkg.version}`.trim();
  return (
    <div className="space-y-3 border-t border-line pt-5 text-sm leading-relaxed">
      <h3 className="font-semibold text-ink">Or install from this page</h3>
      <Notice tone="warn" title="Experimental, not tested on real boards yet">
        <p>VESC Tool is the safe way. Only try this if you can use VESC Tool when it fails.</p>
      </Notice>
      <p className="text-dim">
        Download the package for your chip above and choose the file here. Then connect to the VESC
        Express itself, not to the motor controller. Close VESC Tool first.
      </p>

      <fieldset disabled={!!step} className="min-w-0 space-y-3">
        <div className="rounded-xl border border-line">
          <FileInput
            label="Package for your chip (.vescpkg)"
            accept=".vescpkg"
            file={file}
            onChange={(chosen) => void open(chosen)}
          />
        </div>
        {pkg && (
          <div className="flex flex-wrap gap-2">
            {(
              [
                ['bluetooth', Bluetooth, 'Install over Bluetooth', hasWebBluetooth],
                ['usb', Usb, 'Install over USB', hasWebSerial],
              ] as const
            ).map(
              ([way, Icon, text, available]) =>
                available && (
                  <button
                    key={way}
                    type="button"
                    onClick={() => void install(way, pkg)}
                    className="btn"
                  >
                    <Icon aria-hidden className="h-4 w-4" />
                    {text}
                  </button>
                ),
            )}
          </div>
        )}
      </fieldset>

      {step && !writing && (
        <div className="flex flex-wrap items-center gap-3">
          <p role="status" className="flex items-center gap-2 text-dim">
            <Loader2 aria-hidden className="h-4 w-4 flex-shrink-0 animate-spin text-accent-text" />
            {step}
          </p>
          <button type="button" onClick={() => attempt.current?.abort()} className="btn btn-ghost">
            Cancel
          </button>
        </div>
      )}
      {writing && (
        <FlashProgress
          progress={{ status: 'flashing', progress, detail: `Installing ${label}…` }}
          note="This can take some minutes. Keep the board on, stay close to it and leave this page open."
        />
      )}

      <div ref={result} tabIndex={-1} role="status" className="outline-none">
        {problem && (
          <Notice tone="warn" title={problem.title}>
            <p>{problem.help}</p>
          </Notice>
        )}
        {done && (
          <Notice tone={done.started ? 'ok' : 'warn'} title="The package is installed">
            <p>
              {done.started
                ? `“${done.hardware}” has checked it and started it. The first start can take a minute.`
                : `“${done.hardware}” has checked it, but did not start it. Switch the board off and on.`}{' '}
              Check the lights, the settings and the remote before you ride.
            </p>
          </Notice>
        )}
      </div>

      {question && (
        <Dialog
          title={`Replace the package on “${question.target.hardware}”?`}
          message={`This deletes the package that is on this VESC Express now, whichever it is, and its page in VESC Tool. ${label} takes its place. Lights and remote stop meanwhile, and settings such as the paired remote can go back to their defaults. Do not ride. Keep the board on until it is done.`}
          confirm="Replace"
          onClose={() => question.answer(false)}
          onConfirm={() => question.answer(true)}
        />
      )}
    </div>
  );
}
