import React, { useRef, useState } from 'react';
import { Package, SlidersHorizontal, Terminal as TerminalIcon, Zap } from 'lucide-react';
import Header from './components/Header';
import { ESPService } from './services/espService';
import { TerminalService } from './services/terminal';
import {
  ConnectionError,
  DeviceInfoData,
  FlashProgress as FlashProgressType,
  ReleaseType,
} from './types';
import SettingsPage from './components/SettingsPage';
import FirmwarePage from './components/FirmwarePage';
import { FloatAccessoriesSelector } from './components/FloatAccessoriesSelector';
import { Footer } from './components/Footer';
import { Terminal } from './components/Terminal';
import { DeviceToolsProvider } from './context/DeviceToolsContext';
import { DeviceInfo } from './components/DeviceInfo';
import { ToastProvider, useToast } from './context/ToastContext';
import { Dialog } from './components/ui/Dialog';
import { fetchFirmwareReleases, otaUrl } from './utils/ota';
import { cn } from './utils/cn';
import { describeConnectionError } from './utils/connectionError';
import { isFlashing } from './utils/flash';

const TABS = [
  { id: 'flash', label: 'Flash', icon: Zap, mobileOnly: false },
  { id: 'settings', label: 'Settings', icon: SlidersHorizontal, mobileOnly: false },
  { id: 'console', label: 'Console', icon: TerminalIcon, mobileOnly: true },
  { id: 'accessories', label: 'Float Accessories', icon: Package, mobileOnly: false },
] as const;
type TabId = (typeof TABS)[number]['id'];
type MainTabId = Exclude<TabId, 'console'>;

// Helper function to compare semantic versions
const compareVersions = (v1: string, v2: string): number => {
  const parts1 = v1.replace(/^v/, '').split('.').map(Number);
  const parts2 = v2.replace(/^v/, '').split('.').map(Number);

  for (let i = 0; i < Math.max(parts1.length, parts2.length); i++) {
    const part1 = parts1[i] || 0;
    const part2 = parts2[i] || 0;

    if (part1 > part2) return 1;
    if (part1 < part2) return -1;
  }

  return 0;
};

const AppContent = () => {
  const terminal = useRef<TerminalService>(new TerminalService()).current;
  const espService = useRef<ESPService>(new ESPService(terminal)).current;
  const { toast } = useToast();
  const [isConnecting, setIsConnecting] = useState(false);
  const [downloadingDiagnostics, setDownloadingDiagnostics] = useState(false);
  const [connectionError, setConnectionError] = useState<ConnectionError | null>(null);
  const [activeTab, setActiveTab] = useState<TabId>('flash');
  const [lastMainTab, setLastMainTab] = useState<MainTabId>('flash');
  const [consoleExpanded, setConsoleExpanded] = useState(false);
  const [isDesktop, setIsDesktop] = useState(() =>
    typeof window !== 'undefined' ? window.matchMedia('(min-width: 1024px)').matches : true,
  );

  React.useEffect(() => {
    const mq = window.matchMedia('(min-width: 1024px)');
    const onChange = (event: MediaQueryListEvent) => setIsDesktop(event.matches);
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, []);
  const [flashProgress, setFlashProgress] = useState<FlashProgressType>({
    status: 'idle',
    progress: 0,
  });
  const [deviceInfo, setDeviceInfo] = useState<DeviceInfoData>({
    connected: false,
  });
  const [isElfLoaded, setIsElfLoaded] = useState(false);
  const [errorDialog, setErrorDialog] = useState<{
    title: string;
    message: string;
  } | null>(null);
  const [latestVersion, setLatestVersion] = useState<string | null>(null);

  const selectTab = React.useCallback((next: TabId) => {
    setActiveTab(next);
    if (next !== 'console') {
      setLastMainTab(next);
      setConsoleExpanded(false);
    }
  }, []);

  // Handle device reboot
  React.useEffect(() => {
    console.log('[App] Registering onReboot handler to espService');
    espService.onReboot = async () => {
      console.log('Device reboot detected, refreshing info...');
      toast.info('Device reboot detected, refreshing info...');

      // Wait for boot - increased to 3.5s to ensure device is ready
      await new Promise((r) => setTimeout(r, 3500));

      if (espService.isConnected()) {
        try {
          console.log('[onReboot] Fetching version info...');
          let verInfo = {};
          try {
            verInfo = await espService.getVersionInfo();
            console.log('[onReboot] Version info fetched:', verInfo);
          } catch (err) {
            console.warn('[onReboot] Failed to fetch version info:', err);
          }

          console.log('[onReboot] Checking for coredump...');
          const hasCoredump = await espService.checkCoredump();
          console.log('[onReboot] Coredump check result:', hasCoredump);

          setDeviceInfo((prev) => ({
            ...prev,
            ...verInfo,
            hasCoredump,
          }));

          if (hasCoredump) {
            toast.error('Crash detected (core dump found)');
          }
        } catch (e) {
          console.error('Failed to refresh info after reboot', e);
        }
      } else {
        console.warn('[onReboot] Service not connected');
      }
    };
  }, [espService, toast]);

  const handleSendTerminalCommand = React.useCallback(
    async (command: string) => {
      try {
        await espService.sendCommand(command);
      } catch (error) {
        console.error('Command error:', error);
      }
    },
    [espService],
  );

  const checkForUpdates = async () => {
    try {
      const releases = await fetchFirmwareReleases();
      if (releases && releases.length > 0) {
        const nonNightlyReleases = releases.filter(
          (release) => release.releaseType !== ReleaseType.Nightly,
        );

        if (nonNightlyReleases.length === 0) return;

        let latestRelease = nonNightlyReleases[0];
        for (const release of nonNightlyReleases) {
          const currentVersion = release.version.replace(/^v/, '');
          const latestVersionStr = latestRelease.version.replace(/^v/, '');

          if (compareVersions(currentVersion, latestVersionStr) > 0) {
            latestRelease = release;
          }
        }

        const version = latestRelease.version.replace(/^v/, '');
        setLatestVersion(version);
      }
    } catch (error) {
      console.error('Failed to check for updates:', error);
    }
  };

  const handleConnect = async () => {
    setIsConnecting(true);
    setConnectionError(null);
    // A new connection starts over. Settings only load while no flash result is shown.
    setFlashProgress({ status: 'idle', progress: 0 });
    try {
      setDeviceInfo({ connected: false });
      const info = await espService.connect();
      setDeviceInfo({
        ...info,
        connected: true,
      });
      checkForUpdates();

      if (info.version && info.hardware && info.variant === 'release') {
        try {
          await handleDownloadElf(info.version, info.hardware);
        } catch (error) {
          console.warn('Auto-download ELF failed:', error);
        }
      }
    } catch (error) {
      console.error('Connection error:', error);
      setDeviceInfo({ connected: false });
      setConnectionError(describeConnectionError(error));
    } finally {
      setIsConnecting(false);
    }
  };

  const handleDisconnect = React.useCallback(() => {
    espService.disconnect();
    setDeviceInfo({ connected: false });
  }, [espService]);

  const handleDownloadDiagnostics = async () => {
    setDownloadingDiagnostics(true);
    try {
      const report = await espService.getDiagnostics();
      const blob = new Blob([JSON.stringify(report, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = `pubmote-diagnostics-${new Date().toISOString().replace(/[:.]/g, '-')}.json`;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      if (!report.capture_available)
        toast.info('Memory metrics downloaded; recent device logs are unavailable.');
    } catch (error) {
      toast.error(error instanceof Error ? error.message : 'Unable to download diagnostics');
    } finally {
      setDownloadingDiagnostics(false);
    }
  };

  const handleViewCoredump = async () => {
    if (!isDesktop) {
      setActiveTab('console');
    }
    try {
      await espService.sendCommand('coredump_print');
    } catch (e) {
      console.error(e);
    }
  };

  const handleClearCoredump = async () => {
    try {
      await espService.sendCommand('coredump_erase');
      setDeviceInfo((prev) => ({ ...prev, hasCoredump: false }));
    } catch (e) {
      console.error(e);
    }
  };

  const handleLoadElf = React.useCallback(
    async (file: File) => {
      try {
        await espService.setElf(file);
        setIsElfLoaded(true);
        terminal.log(`Loaded debug symbols from ${file.name}`, 'success');
      } catch (error) {
        console.error('Failed to load ELF:', error);
        terminal.log('Failed to load debug symbols', 'error');
        setIsElfLoaded(false);
      }
    },
    [espService, terminal],
  );

  const handleDownloadElf = async (
    versionOverride?: string,
    hardwareOverride?: string,
    isManual: boolean = false,
  ) => {
    const version = versionOverride || deviceInfo.version;
    const hardware = hardwareOverride || deviceInfo.hardware;

    if (!version || !hardware) {
      if (isManual) {
        toast.error('Cannot download symbols: missing firmware version/hardware info');
      }
      return;
    }

    try {
      const tag = /^\d/.test(version) ? `v${version}` : version;
      const symbolsUrl = otaUrl('/ota/v1/symbols');
      symbolsUrl.searchParams.set('tag', tag);
      symbolsUrl.searchParams.set('board', hardware);
      const response = await fetch(symbolsUrl, { cache: 'no-store' });
      if (!response.ok)
        throw new Error(`Matching debug symbols unavailable: HTTP ${response.status}`);
      const elfAsset: { name: string; url: string; githubUrl: string } = await response.json();
      const downloadUrl = elfAsset.url;

      try {
        const toastId = toast.info(`Downloading ${elfAsset.name}...`, 0);

        try {
          const fileRes = await fetch(downloadUrl, { cache: 'no-store' });
          if (!fileRes.ok) throw new Error(`Download failed: ${fileRes.statusText}`);

          const blob = await fileRes.blob();
          const file = new File([blob], elfAsset.name, { type: 'application/octet-stream' });

          await handleLoadElf(file);
        } finally {
          toast.dismiss(toastId);
        }
      } catch (downloadError) {
        console.warn('Debug symbol download failed:', downloadError);
        if (isManual) {
          setErrorDialog({
            title: 'Download Failed',
            message: 'Auto-download failed. Opening browser to download manually.',
          });
          window.open(elfAsset.githubUrl, '_blank');
        }
      }
    } catch (error) {
      console.error('Failed to fetch release info:', error);
      if (isManual) {
        setErrorDialog({
          title: 'Error Checking Releases',
          message: error instanceof Error ? error.message : 'Unknown error occurred',
        });
      }
    }
  };

  React.useEffect(() => {
    espService.onDisconnect = () => {
      handleDisconnect();
      toast.error('The remote was disconnected');
    };
    return () => {
      espService.onDisconnect = undefined;
    };
  }, [espService, handleDisconnect, toast]);

  const handleTabKey = (event: React.KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    const visibleTabs = isDesktop ? TABS.filter((tab) => !tab.mobileOnly) : TABS;
    event.preventDefault();
    const current = isDesktop && activeTab === 'console' ? lastMainTab : activeTab;
    const index = visibleTabs.findIndex(({ id }) => id === current);
    const next = visibleTabs[(index + step + visibleTabs.length) % visibleTabs.length].id;
    selectTab(next);
    document.getElementById(`tab-${next}`)?.focus();
  };

  const hasUpdate =
    latestVersion && deviceInfo.version && compareVersions(latestVersion, deviceInfo.version) > 0;
  const visibleTab: TabId = isDesktop && activeTab === 'console' ? lastMainTab : activeTab;

  return (
    <div className="flex min-h-screen flex-col">
      <Header
        connected={deviceInfo.connected}
        isConnecting={isConnecting}
        isFlashing={isFlashing(flashProgress)}
        onConnect={() => void handleConnect()}
        onDisconnect={handleDisconnect}
      />

      {errorDialog && <Dialog {...errorDialog} onClose={() => setErrorDialog(null)} />}

      <main className="mx-auto w-full max-w-[1400px] flex-1 px-4 pt-5 sm:px-6">
        <DeviceToolsProvider
          terminal={terminal}
          espService={espService}
          deviceInfo={deviceInfo}
          setDeviceInfo={setDeviceInfo}
          flashProgress={flashProgress}
          setFlashProgress={setFlashProgress}
          sendTerminalCommand={handleSendTerminalCommand}
          disconnect={handleDisconnect}
        >
          <div
            className={cn(
              'grid grid-cols-1 items-start gap-5',
              !consoleExpanded && 'lg:grid-cols-[minmax(0,1.28fr)_minmax(380px,0.92fr)] lg:gap-6',
            )}
          >
            {/* Remote status: top card on mobile, top-right companion card on desktop */}
            <div className={cn('min-w-0', !consoleExpanded && 'lg:col-start-2 lg:row-start-1')}>
              <DeviceInfo
                deviceInfo={deviceInfo}
                flashProgress={flashProgress}
                isConnecting={isConnecting}
                connectionError={connectionError}
                onViewCoredump={handleViewCoredump}
                onClearCoredump={handleClearCoredump}
                onDownloadDiagnostics={handleDownloadDiagnostics}
                downloadingDiagnostics={downloadingDiagnostics}
                onOpenFlash={visibleTab !== 'flash' ? () => selectTab('flash') : undefined}
                update={hasUpdate ? latestVersion : null}
              />
            </div>

            {/* Primary task workspace: below remote status on mobile, left stage on desktop */}
            <div
              className={cn(
                'min-w-0',
                consoleExpanded ? 'lg:hidden' : 'lg:col-start-1 lg:row-span-3 lg:row-start-1',
              )}
            >
              <div
                role="tablist"
                aria-label="Workspace sections"
                onKeyDown={handleTabKey}
                className="mb-4 flex items-center gap-1 rounded-xl border border-line bg-surface p-1 shadow-card"
              >
                {TABS.map(({ id, label, icon: Icon, mobileOnly }) => {
                  const isActive = visibleTab === id;
                  return (
                    <button
                      key={id}
                      type="button"
                      id={`tab-${id}`}
                      role="tab"
                      aria-selected={isActive}
                      aria-controls={`panel-${id}`}
                      tabIndex={isActive ? 0 : -1}
                      onClick={() => selectTab(id)}
                      className={cn(
                        'relative inline-flex flex-1 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg px-2 py-2 text-xs font-semibold transition-colors sm:flex-initial sm:px-3.5 sm:text-sm',
                        mobileOnly && 'lg:hidden',
                        isActive
                          ? 'bg-accent-soft text-accent-text'
                          : 'text-dim hover:bg-raised hover:text-ink',
                      )}
                    >
                      <Icon aria-hidden className="hidden h-4 w-4 flex-shrink-0 sm:inline-block" />
                      <span>{label}</span>
                      {id === 'console' && deviceInfo.hasCoredump && (
                        <span
                          aria-label="Crash report available"
                          className="h-2 w-2 rounded-full bg-bad"
                        />
                      )}
                    </button>
                  );
                })}
              </div>

              {/* Flash stays mounted to retain the chosen firmware */}
              <div
                id="panel-flash"
                role="tabpanel"
                aria-labelledby="tab-flash"
                hidden={visibleTab !== 'flash'}
              >
                <FirmwarePage
                  onLoadElf={handleLoadElf}
                  onOpenSettings={() => selectTab('settings')}
                  onConnect={() => void handleConnect()}
                  isConnecting={isConnecting}
                />
              </div>

              <div
                id="panel-settings"
                role="tabpanel"
                aria-labelledby="tab-settings"
                hidden={visibleTab !== 'settings'}
              >
                {visibleTab === 'settings' && <SettingsPage />}
              </div>

              <div
                id="panel-accessories"
                role="tabpanel"
                aria-labelledby="tab-accessories"
                hidden={visibleTab !== 'accessories'}
              >
                {visibleTab === 'accessories' && <FloatAccessoriesSelector />}
              </div>
            </div>

            {/* Live console: dedicated mobile tab, persistent companion panel on desktop */}
            <div
              id="panel-console"
              role={isDesktop ? undefined : 'tabpanel'}
              aria-labelledby={isDesktop ? undefined : 'tab-console'}
              className={cn(
                'min-w-0',
                !consoleExpanded && 'lg:col-start-2 lg:row-start-2',
                !isDesktop && activeTab !== 'console' && 'hidden',
              )}
            >
              <Terminal
                terminal={terminal}
                onSendCommand={handleSendTerminalCommand}
                visible={isDesktop || activeTab === 'console'}
                disabled={!deviceInfo.connected}
                deviceInfo={deviceInfo}
                onLoadElf={handleLoadElf}
                onDownloadElf={() => handleDownloadElf(undefined, undefined, true)}
                isElfLoaded={isElfLoaded}
                getCompletions={espService.getCompletions}
                expanded={consoleExpanded}
                onToggleExpand={() => setConsoleExpanded((prev) => !prev)}
              />
            </div>
          </div>
        </DeviceToolsProvider>
      </main>

      <Footer />
    </div>
  );
};

const App = () => {
  return (
    <ToastProvider>
      <AppContent />
    </ToastProvider>
  );
};

export default App;
