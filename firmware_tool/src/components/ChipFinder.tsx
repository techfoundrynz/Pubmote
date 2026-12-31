import React from 'react';
import { Bluetooth, Loader2, Search, Usb } from 'lucide-react';
import { type ExpressBoard, findExpressBoards } from '../services/chipFinder';
import { hasWebBluetooth, openBluetooth, openUsb } from '../services/vescLink';
import { hasWebSerial } from '../utils/connectionError';
import { chipLabel, UNIVERSAL } from '../utils/floatAccessories';
import { chipFromMarking, findBoards } from '../utils/vescBoards';
import { Notice } from './ui/Notice';

type Way = 'bluetooth' | 'usb';

interface Found {
  chip: string;
  /** How the chip is known. */
  detail: string;
}

interface Problem {
  title: string;
  help: string;
}

const PANEL = 'space-y-3 rounded-xl border border-line bg-inset p-4 text-sm leading-relaxed';

const VESC_TOOL_HELP = (
  <>
    In VESC Tool, connect to the VESC Express, open LispBM and send{' '}
    <code className="whitespace-nowrap font-mono">(sysinfo 'hw-target)</code> under “Console” on
    desktop or “REPL” on mobile.
  </>
);

function describeError(error: unknown, way: Way): Problem {
  if (error instanceof Error && error.name === 'NotFoundError')
    return {
      title: 'No board chosen',
      help:
        way === 'usb'
          ? 'If your board was not in the list, try another cable. Some can only charge.'
          : 'If your board was not in the list, check that it is on, that Bluetooth is on in its settings, and that VESC Tool or another app is not connected to it.',
    };
  return {
    title: 'Could not connect',
    help:
      way === 'usb'
        ? 'Another app or browser tab may use this port. Close it, plug the board in again and try again.'
        : 'Go closer to the board, close VESC Tool and other apps, and try again. If the board has a Bluetooth PIN, enter it when you are asked.',
  };
}

/** Finds the chip of a VESC Express, by asking the board or by what the user knows about it. */
export function ChipFinder({
  chips,
  onChoose,
}: {
  /** Chips that have a package. */
  chips: string[];
  onChoose: (choice: string) => void;
}) {
  const [open, setOpen] = React.useState<'lookup' | 'connect' | null>(null);
  const [found, setFound] = React.useState<Found | null>(null);
  const result = React.useRef<HTMLDivElement>(null);

  // The button that was used is gone after this, so the focus goes to the result.
  const finish = (choice: string, next: Found | null) => {
    onChoose(choice);
    setFound(next);
    setOpen(null);
    result.current?.focus();
  };
  const use = (next: Found) => finish(chips.includes(next.chip) ? next.chip : '', next);
  const toggle = (way: 'lookup' | 'connect') => {
    setFound(null);
    setOpen(open === way ? null : way);
  };

  return (
    <div className="space-y-2.5">
      <p className="text-sm text-dim">Not sure? Find it in one of these ways:</p>
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {(
          [
            ['lookup', Search, 'Look it up', 'You do not need the board'],
            ['connect', Bluetooth, 'Ask the board', 'Over Bluetooth or USB'],
          ] as const
        ).map(([way, Icon, title, hint]) => (
          <button
            key={way}
            type="button"
            onClick={() => toggle(way)}
            aria-expanded={open === way}
            className="btn justify-start gap-3 py-2.5 text-left aria-expanded:border-accent-text"
          >
            <Icon aria-hidden className="h-4 w-4 flex-shrink-0 text-accent-text" />
            <span>
              {title}
              <span className="block font-normal text-dim">{hint}</span>
            </span>
          </button>
        ))}
      </div>

      {open === 'lookup' && (
        <Lookup
          onFound={use}
          onUnknown={() => onChoose('')}
          onUniversal={() => finish(UNIVERSAL, null)}
        />
      )}
      {open === 'connect' && <Connect onStart={() => onChoose('')} onFound={use} />}

      <div ref={result} tabIndex={-1} role="status" className="outline-none">
        {found && (
          <Notice
            tone={chips.includes(found.chip) ? 'ok' : 'warn'}
            title={`Your board has an ${chipLabel(found.chip)}`}
          >
            <p>
              {found.detail}{' '}
              {chips.includes(found.chip)
                ? 'The package for this chip is chosen.'
                : 'There is no package for this chip.'}
            </p>
          </Notice>
        )}
      </div>
    </div>
  );
}

function ChipButton({ name, chip, onClick }: { name: string; chip: string; onClick: () => void }) {
  return (
    <li>
      <button type="button" onClick={onClick} className="btn w-full justify-between text-left">
        <span className="min-w-0 break-words">{name}</span>
        <span className="flex-shrink-0 text-accent-text">{chipLabel(chip)}</span>
      </button>
    </li>
  );
}

function Lookup({
  onFound,
  onUnknown,
  onUniversal,
}: {
  onFound: (found: Found) => void;
  onUnknown: () => void;
  onUniversal: () => void;
}) {
  const [text, setText] = React.useState('');
  const [unknown, setUnknown] = React.useState(false);
  const boards = findBoards(text);
  const marking = chipFromMarking(text);

  return (
    <div className={PANEL}>
      <div className="space-y-1.5">
        <label htmlFor="express-board" className="block font-semibold text-ink">
          Name of the board, or the text on its chip
        </label>
        <input
          id="express-board"
          type="text"
          autoFocus
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setUnknown(false);
          }}
          autoComplete="off"
          spellCheck={false}
          aria-describedby="express-board-help"
          className="field"
        />
        <ul id="express-board-help" className="list-disc space-y-1 pl-5 text-dim">
          <li>The name from the shop or from VESC Tool, such as “Trampa VESC Express”</li>
          <li>The text on the metal cover or the chip, such as “ESP32-C3-MINI-1”</li>
          <li>The chip from the shop page, such as “ESP32-S3”</li>
        </ul>
      </div>

      <div aria-live="polite" className="space-y-3">
        {marking === 'family' && (
          <p className="text-warn">
            “ESP32” alone is not enough, as many chips are called that. Look for the letters after
            it, such as C3 or S3. The first ESP32 has none, but says WROOM-32, WROVER or PICO.
          </p>
        )}
        {((marking && marking !== 'family') || boards.length > 0) && (
          <ul className="max-h-64 space-y-2 overflow-y-auto p-0.5">
            {marking && marking !== 'family' && (
              <ChipButton
                name={text.trim()}
                chip={marking}
                onClick={() =>
                  onFound({ chip: marking, detail: `“${text.trim()}” stands for this chip.` })
                }
              />
            )}
            {boards.map(({ name, chip }) => (
              <ChipButton
                key={name}
                name={name}
                chip={chip}
                onClick={() => onFound({ chip, detail: `The “${name}” is made with it.` })}
              />
            ))}
          </ul>
        )}
        {text.trim().length > 1 && !marking && boards.length === 0 && (
          <p className="text-dim">
            We do not know the chip of this board. Try the text on its chip, or ask the seller.
          </p>
        )}
      </div>

      {unknown ? (
        <Notice tone="warn" title="The chip is not known" role="status">
          <p>
            It is best to wait until you have the board, and then use “Ask the board”. Or check it
            yourself: {VESC_TOOL_HELP}
          </p>
          <p>
            If you cannot wait, take the universal package. It is made for all chips, but can be too
            large. Then it installs, but does not start, and VESC Tool shows “Flash memory is full”.
            In that case, install the package for your chip.
          </p>
          <button type="button" onClick={onUniversal} className="btn">
            Use the universal package
          </button>
        </Notice>
      ) : (
        <button
          type="button"
          onClick={() => {
            onUnknown();
            setUnknown(true);
          }}
          className="btn"
        >
          I don’t know
        </button>
      )}
    </div>
  );
}

function Connect({ onStart, onFound }: { onStart: () => void; onFound: (found: Found) => void }) {
  const [step, setStep] = React.useState('');
  const [problem, setProblem] = React.useState<Problem | null>(null);
  const [boards, setBoards] = React.useState<ExpressBoard[]>([]);
  const search = React.useRef<AbortController | null>(null);
  React.useEffect(() => () => search.current?.abort(), []);

  const choose = (hardware: string, chip: string) =>
    onFound({ chip, detail: `Your VESC Express is a “${hardware}”.` });

  const start = async (way: Way) => {
    const controller = new AbortController();
    const { signal } = controller;
    search.current = controller;
    // The chip of another board must not stay chosen if this one does not tell its own.
    onStart();
    setProblem(null);
    setBoards([]);
    setStep('Choose your board in the window of the browser…');
    try {
      const link = await (way === 'usb' ? openUsb : openBluetooth)(signal);
      if (!signal.aborted) setStep('Asking the board. This can take a few seconds…');
      const { answered, boards: found } = await findExpressBoards(link, signal).finally(() =>
        link.close(),
      );
      if (signal.aborted) return;
      if (!answered)
        setProblem({
          title: 'No answer',
          help: 'This is not a VESC Express or a motor controller, or its firmware does not run. Check that you did not choose your remote.',
        });
      else if (found.length === 0)
        setProblem({
          title: 'No VESC Express found',
          help: 'A motor controller answered, but no VESC Express behind it. Connect to the VESC Express itself, or look it up.',
        });
      else if (found.every(({ chip }) => !chip))
        setProblem({
          title: 'The chip is still not known',
          help: `“${found[0].hardware}” answered, but its firmware is too old to tell the chip. Look it up, or update the firmware of the VESC Express in VESC Tool.`,
        });
      else if (found.length === 1) choose(found[0].hardware, found[0].chip!);
      else setBoards(found);
    } catch (error) {
      if (signal.aborted) return;
      console.error('Failed to ask the board for its chip:', error);
      setProblem(describeError(error, way));
    } finally {
      if (!signal.aborted) setStep('');
    }
  };

  if (!hasWebBluetooth && !hasWebSerial)
    return (
      <div className={PANEL}>
        <p className="text-ink">
          This browser cannot connect to a board. Use Chrome or Edge on a computer or an Android
          phone, or look it up.
        </p>
        <p className="text-dim">{VESC_TOOL_HELP}</p>
      </div>
    );

  return (
    <div className={PANEL}>
      <p className="text-dim">
        Switch the board on and close VESC Tool. You can choose the VESC Express or the motor
        controller. This only reads the name and the chip, and changes nothing. Do not ride
        meanwhile.
      </p>
      <div className="flex flex-wrap gap-2">
        {(
          [
            ['bluetooth', Bluetooth, 'Bluetooth', hasWebBluetooth],
            ['usb', Usb, 'USB', hasWebSerial],
          ] as const
        ).map(
          ([way, Icon, label, available]) =>
            available && (
              <button
                key={way}
                type="button"
                onClick={() => void start(way)}
                disabled={!!step}
                className="btn"
              >
                <Icon aria-hidden className="h-4 w-4" />
                {label}
              </button>
            ),
        )}
        {step && (
          <button
            type="button"
            onClick={() => {
              search.current?.abort();
              setStep('');
            }}
            className="btn btn-ghost"
          >
            Cancel
          </button>
        )}
      </div>
      <div role="status" className="space-y-3">
        {step && (
          <p className="flex items-center gap-2 text-dim">
            <Loader2 aria-hidden className="h-4 w-4 flex-shrink-0 animate-spin text-accent-text" />
            {step}
          </p>
        )}
        {problem && (
          <Notice tone="warn" title={problem.title}>
            <p>{problem.help}</p>
          </Notice>
        )}
        {boards.length > 0 && (
          <>
            <p className="font-semibold text-ink">
              More than one VESC Express answered. Which one is for Float Accessories?
            </p>
            <ul className="space-y-2">
              {boards.map(({ hardware, chip }, index) =>
                chip ? (
                  <ChipButton
                    key={index}
                    name={hardware}
                    chip={chip}
                    onClick={() => choose(hardware, chip)}
                  />
                ) : (
                  <li key={index} className="text-dim">
                    {hardware}: chip not known
                  </li>
                ),
              )}
            </ul>
          </>
        )}
      </div>
    </div>
  );
}
