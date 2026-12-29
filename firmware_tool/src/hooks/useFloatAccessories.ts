import { useEffect, useState } from 'react';
import type { FirmwareVersion } from '../types';
import { fetchFloatAccessoriesReleases } from '../utils/floatAccessories';

// Then the page links to the releases instead.
const TIMEOUT_MS = 10000;

export function useFloatAccessories() {
  const [versions, setVersions] = useState<FirmwareVersion[]>([]);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let active = true;
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), TIMEOUT_MS);
    async function loadReleases() {
      try {
        const releases = await fetchFloatAccessoriesReleases(controller.signal);
        if (active) setVersions(releases);
      } catch (err) {
        if (!active) return;
        console.error('Failed to load Float Accessories releases:', err);
        setFailed(true);
      } finally {
        clearTimeout(timeout);
        if (active) setLoading(false);
      }
    }
    void loadReleases();
    return () => {
      active = false;
      clearTimeout(timeout);
      controller.abort();
    };
  }, []);

  return { versions, loading, failed };
}
