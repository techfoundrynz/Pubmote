import React, { Suspense, lazy } from 'react';
import { DocsPage } from './components/DocsPage';
import { docsRoute, usePath } from './utils/route';

// A phone that only reads a guide does not load the tool.
const Tool = lazy(() => import('./App'));

/** The tool, and the guides at `/docs/`. The tool stays open behind a guide, with its connection to the remote. */
export function Site() {
  const route = docsRoute(usePath());
  const toolOpened = React.useRef(false);
  toolOpened.current ||= route === null;

  React.useEffect(() => {
    if (route === null) document.title = 'Pubmote';
  }, [route]);

  return (
    <>
      {toolOpened.current && (
        <div hidden={route !== null}>
          <Suspense>
            <Tool />
          </Suspense>
        </div>
      )}
      {route !== null && <DocsPage route={route} />}
    </>
  );
}
