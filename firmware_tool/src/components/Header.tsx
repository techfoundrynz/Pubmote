import type React from 'react';
import { BookOpen, Loader2, Moon, Sun, Unplug, Usb } from 'lucide-react';
import { useTheme } from '../utils/theme';
import { hasWebSerial } from '../utils/connectionError';

interface HeaderProps {
  connected: boolean;
  isConnecting: boolean;
  isFlashing: boolean;
  onConnect: () => void;
  onDisconnect: () => void;
}

/** The bar at the top of the tool and of the docs. */
export function SiteHeader({ section, children }: { section: string; children: React.ReactNode }) {
  const { theme, toggleTheme } = useTheme();
  const themeLabel = theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode';

  return (
    <header className="site-header sticky top-0 z-30 border-b border-line bg-page/90 backdrop-blur-md">
      <div className="mx-auto flex h-14 max-w-[1400px] items-center justify-between gap-3 px-4 sm:px-6">
        <a href="/" className="flex min-w-0 items-center gap-2.5 rounded-lg">
          <img
            src="/favicon.svg"
            alt=""
            aria-hidden
            className="h-7 w-7 flex-shrink-0 rounded-full ring-1 ring-line"
          />
          <h1 className="flex min-w-0 items-baseline gap-2.5 truncate">
            <span className="text-xl font-semibold leading-none tracking-tight text-ink">
              pubmote
            </span>
            <span className="hidden border-l border-line-strong pl-2.5 text-xs font-medium text-dim sm:inline">
              {section}
            </span>
          </h1>
        </a>

        <div className="flex flex-shrink-0 items-center gap-2">
          {children}

          <button
            type="button"
            onClick={toggleTheme}
            title={themeLabel}
            aria-label={themeLabel}
            className="btn btn-ghost btn-sm h-8 w-8 px-0"
          >
            {theme === 'dark' ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
          </button>
        </div>
      </div>
    </header>
  );
}

const Header = ({ connected, isConnecting, isFlashing, onConnect, onDisconnect }: HeaderProps) => (
  <SiteHeader section="Firmware Tool">
    <a href="/docs/" className="btn btn-ghost btn-sm">
      <BookOpen aria-hidden className="h-3.5 w-3.5" />
      Docs
    </a>
    {connected ? (
      <div className="flex items-center gap-2">
        <span className="hidden items-center gap-1.5 rounded-full bg-ok-soft px-2.5 py-1 text-xs font-medium text-ok sm:inline-flex">
          <span className="h-1.5 w-1.5 rounded-full bg-ok" aria-hidden />
          {isFlashing ? 'Flashing' : 'Connected'}
        </span>
        <button type="button" onClick={onDisconnect} disabled={isFlashing} className="btn btn-sm">
          <Unplug aria-hidden className="h-3.5 w-3.5" />
          <span>Disconnect</span>
        </button>
      </div>
    ) : hasWebSerial ? (
      <button
        type="button"
        onClick={onConnect}
        disabled={isConnecting}
        className="btn btn-primary btn-sm px-3"
      >
        {isConnecting ? (
          <Loader2 aria-hidden className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <Usb aria-hidden className="h-3.5 w-3.5" />
        )}
        <span>{isConnecting ? 'Connecting…' : 'Connect'}</span>
      </button>
    ) : (
      <span className="rounded-full bg-warn-soft px-2.5 py-1 text-xs font-medium text-warn">
        No Web Serial
      </span>
    )}
  </SiteHeader>
);

export default Header;
