import React, { useRef, useState } from 'react';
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

const TABS = [
  { id: 'flash', label: 'Flash' },
  { id: 'settings', label: 'Settings' },
  { id: 'console', label: 'Console' },
  { id: 'accessories', label: 'Float Accessories' },
] as const;
type TabId = (typeof TABS)[number]['id'];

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
        // Filter out nightly builds (releases with "nightly" in tag_name)
        const nonNightlyReleases = releases.filter(
          (release) => release.releaseType !== ReleaseType.Nightly,
        );

        if (nonNightlyReleases.length === 0) return;

        // Find the latest version by comparing all non-nightly releases
        let latestRelease = nonNightlyReleases[0];
        for (const release of nonNightlyReleases) {
          const currentVersion = release.version.replace(/^v/, '');
          const latestVersionStr = latestRelease.version.replace(/^v/, '');

          if (compareVersions(currentVersion, latestVersionStr) > 0) {
            latestRelease = release;
          }
        }

        // Extract version from tag_name (e.g., "v1.2.3" -> "1.2.3")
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
    // A new connection starts over. The settings only load while no flash result is shown.
    setFlashProgress({ status: 'idle', progress: 0 });
    try {
      setDeviceInfo({ connected: false });
      const info = await espService.connect();
      setDeviceInfo({
        ...info,
        connected: true,
      });
      // Check for updates after successful connection
      checkForUpdates();

      // Automatically download ELF if version and hardware are available
      // Only auto-download for release builds (variant === 'release')
      if (info.version && info.hardware && info.variant === 'release') {
        try {
          await handleDownloadElf(info.version, info.hardware);
        } catch (error) {
          // Silently fail - user can manually download if needed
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

  const handleDisconnect = () => {
    espService.disconnect();
    setDeviceInfo({ connected: false });
  };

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
    setActiveTab('console');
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

  // Set up the disconnect handler
  React.useEffect(() => {
    espService.onDisconnect = () => {
      handleDisconnect();
      toast.error('The remote was disconnected');
    };
    return () => {
      espService.onDisconnect = undefined;
    };
  }, [espService, handleDisconnect, toast]);

  // Arrow keys move between tabs, as the tab pattern of ARIA asks for
  const handleTabKey = (event: React.KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const index = TABS.findIndex(({ id }) => id === activeTab);
    const next = TABS[(index + step + TABS.length) % TABS.length].id;
    setActiveTab(next);
    document.getElementById(`tab-${next}`)?.focus();
  };

  const panel = (id: TabId) => ({
    id: `panel-${id}`,
    role: 'tabpanel',
    'aria-labelledby': `tab-${id}`,
    hidden: activeTab !== id,
  });

  const hasUpdate =
    latestVersion && deviceInfo.version && compareVersions(latestVersion, deviceInfo.version) > 0;

  return (
    <div className="mx-auto max-w-6xl px-4 sm:px-6">
      <Header />
      {errorDialog && <Dialog {...errorDialog} onClose={() => setErrorDialog(null)} />}
      <main className="grid gap-x-14 gap-y-6 pt-2 lg:grid-cols-[17rem_minmax(0,1fr)]">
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
          <DeviceInfo
            deviceInfo={deviceInfo}
            flashProgress={flashProgress}
            isConnecting={isConnecting}
            connectionError={connectionError}
            onConnect={handleConnect}
            onDisconnect={handleDisconnect}
            onViewCoredump={handleViewCoredump}
            onClearCoredump={handleClearCoredump}
            onDownloadDiagnostics={handleDownloadDiagnostics}
            downloadingDiagnostics={downloadingDiagnostics}
            update={hasUpdate ? latestVersion : null}
          />

          <div className="min-w-0">
            <div
              role="tablist"
              aria-label="Pages"
              onKeyDown={handleTabKey}
              className="mb-6 flex gap-x-4 sm:gap-x-6 overflow-x-auto border-b border-line"
            >
              {TABS.map(({ id, label }) => (
                <button
                  key={id}
                  type="button"
                  id={`tab-${id}`}
                  role="tab"
                  aria-selected={activeTab === id}
                  aria-controls={`panel-${id}`}
                  tabIndex={activeTab === id ? 0 : -1}
                  onClick={() => setActiveTab(id)}
                  className={cn(
                    'whitespace-nowrap border-b-2 border-transparent py-3 font-display text-base font-semibold text-dim -outline-offset-2 hover:text-ink',
                    activeTab === id && 'border-accent text-ink',
                  )}
                >
                  {label}
                </button>
              ))}
            </div>

            {/* These two stay mounted: one keeps the chosen firmware, the other collects the log */}
            <div {...panel('flash')}>
              <FirmwarePage
                onLoadElf={handleLoadElf}
                onOpenSettings={() => setActiveTab('settings')}
              />
            </div>
            <div {...panel('console')}>
              <Terminal
                terminal={terminal}
                onSendCommand={handleSendTerminalCommand}
                visible={activeTab === 'console'}
                disabled={!deviceInfo.connected}
                deviceInfo={deviceInfo}
                onLoadElf={handleLoadElf}
                onDownloadElf={() => handleDownloadElf(undefined, undefined, true)}
                isElfLoaded={isElfLoaded}
                getCompletions={espService.getCompletions}
              />
            </div>
            <div {...panel('settings')}>{activeTab === 'settings' && <SettingsPage />}</div>
            <div {...panel('accessories')}>
              {activeTab === 'accessories' && <FloatAccessoriesSelector />}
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
