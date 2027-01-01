import React, { Suspense, lazy } from 'react';
import {
  HeadContent,
  Outlet,
  Scripts,
  createRootRoute,
  useHydrated,
  useMatch,
  useRouter,
} from '@tanstack/react-router';
import { isSitePath } from '../utils/links';
import '../index.css';

// A phone that only reads a guide does not load the tool.
const Tool = lazy(() => import('../App'));

/** Before anything shows, so that the page does not flash in the other colors. */
const THEME = `document.documentElement.classList.add(localStorage.getItem('theme') ?? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark'))`;

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: 'utf-8' },
      { name: 'viewport', content: 'width=device-width, initial-scale=1.0' },
      { title: 'Pubmote' },
    ],
    links: [
      { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' },
      { rel: 'alternate icon', type: 'image/x-icon', href: '/favicon.ico' },
    ],
  }),
  component: Root,
});

/** The tool stays open behind a guide, with its connection to the remote. */
function Root() {
  const router = useRouter();
  const hydrated = useHydrated();
  const isTool = useMatch({ from: '/', shouldThrow: false }) !== undefined;
  const toolOpened = React.useRef(false);
  toolOpened.current ||= isTool && hydrated;

  /** Follows a link inside the website without loading it again, which would end the connection to the remote. */
  const followLink = (event: React.MouseEvent) => {
    const { button, metaKey, ctrlKey, shiftKey, altKey } = event;
    if (event.defaultPrevented || button !== 0 || metaKey || ctrlKey || shiftKey || altKey) return;
    const link = event.target instanceof Element && event.target.closest('a');
    if (!link || link.target || link.origin !== location.origin) return;
    if (!isSitePath(link.pathname) || (link.pathname === location.pathname && link.hash)) return;
    event.preventDefault();
    void router.navigate({ to: link.pathname, hash: decodeURIComponent(link.hash.slice(1)) });
  };

  return (
    <html lang="en" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: THEME }} />
        <HeadContent />
      </head>
      <body onClick={followLink}>
        {toolOpened.current && (
          <div hidden={!isTool}>
            <Suspense>
              <Tool />
            </Suspense>
          </div>
        )}
        <Outlet />
        <Scripts />
      </body>
    </html>
  );
}
