import React from 'react';
import { Search } from 'lucide-react';
import { loadSearch, pages } from 'virtual:docs';
import { searchDocs } from '../utils/docsSearch';

/** Finds a section in all guides. The texts load with the first use. */
export function DocsSearch() {
  const [query, setQuery] = React.useState('');
  const [index, setIndex] = React.useState<Awaited<ReturnType<typeof loadSearch>> | null>(null);
  const [failed, setFailed] = React.useState(false);
  const input = React.useRef<HTMLInputElement>(null);
  const load = () => {
    if (index) return;
    setFailed(false);
    loadSearch().then(setIndex, () => setFailed(true));
  };

  React.useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing =
        event.target instanceof Element && event.target.matches('input, textarea, select');
      if (
        (event.key === '/' && !typing) ||
        (event.key === 'k' && (event.ctrlKey || event.metaKey))
      ) {
        event.preventDefault();
        input.current?.focus();
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);

  const results = index ? searchDocs(query, pages, index) : [];
  const list = React.useRef<HTMLUListElement>(null);
  const close = () => {
    setQuery('');
    input.current?.blur();
  };

  return (
    <div role="search" onKeyDown={(event) => event.key === 'Escape' && close()}>
      <div className="relative">
        <Search
          aria-hidden
          className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted"
        />
        <input
          ref={input}
          type="search"
          value={query}
          onFocus={load}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => event.key === 'Enter' && list.current?.querySelector('a')?.click()}
          placeholder="Search"
          aria-label="Search the docs"
          autoComplete="off"
          className="field pl-9"
        />
      </div>
      {query.trim() && (
        <div aria-live="polite" className="mt-2">
          {results.length > 0 ? (
            <ul ref={list} className="card max-h-[60vh] overflow-y-auto p-1">
              {results.map(({ url, page, title, text }) => (
                <li key={url}>
                  <a
                    href={url}
                    onClick={close}
                    className="block rounded-lg px-3 py-2 hover:bg-raised"
                  >
                    <span className="block text-sm font-medium text-ink">{title}</span>
                    {title !== page && <span className="block text-xs text-muted">{page}</span>}
                    <span className="block text-xs text-dim">{text}</span>
                  </a>
                </li>
              ))}
            </ul>
          ) : (
            <p className="px-1 text-sm text-dim">
              {failed ? 'The search did not load.' : index ? 'Nothing found.' : 'Searching…'}
            </p>
          )}
        </div>
      )}
    </div>
  );
}
