import { useSyncExternalStore } from 'react';

const DOCS = '/docs/';

/** The guide in an address, `''` for the list of all guides, or `null` for the tool. */
export function docsRoute(path: string): string | null {
  const full = path.endsWith('/') ? path : path + '/';
  return full.startsWith(DOCS) ? full.slice(DOCS.length, -1) : null;
}

export function navigate(url: string) {
  if (new URL(url, location.href).href !== location.href) history.pushState(null, '', url);
  window.scrollTo(0, 0);
  window.dispatchEvent(new PopStateEvent('popstate'));
}

/** Follows a link inside the website without loading it again, which would end the connection to the remote. */
function followLink(event: MouseEvent) {
  const { button, metaKey, ctrlKey, shiftKey, altKey } = event;
  if (event.defaultPrevented || button !== 0 || metaKey || ctrlKey || shiftKey || altKey) return;
  const link = event.target instanceof Element && event.target.closest('a');
  if (!link || link.target || link.origin !== location.origin) return;
  if (link.pathname !== '/' && docsRoute(link.pathname) === null) return;
  if (link.pathname === location.pathname && link.hash) return;
  event.preventDefault();
  navigate(link.href);
}

function subscribe(onChange: () => void) {
  window.addEventListener('popstate', onChange);
  document.addEventListener('click', followLink);
  return () => {
    window.removeEventListener('popstate', onChange);
    document.removeEventListener('click', followLink);
  };
}

/** Use it in one place only: it also handles the clicks on links. */
export const usePath = () => useSyncExternalStore(subscribe, () => location.pathname);
