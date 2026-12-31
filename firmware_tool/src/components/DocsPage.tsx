import React from 'react';
import { ArrowLeft, ArrowRight, ChevronDown, Pencil } from 'lucide-react';
import { type DocPage, loadPage, pages } from 'virtual:docs';
import { cn } from '../utils/cn';
import { DocsSearch } from './DocsSearch';
import { Footer } from './Footer';
import { SiteHeader } from './Header';

const docUrl = (route: string) => `/docs/${route}/`;
const groups = [...new Set(pages.map(({ group }) => group))];

/** Pages that were shown before open without a wait. */
const loaded = new Map<string, DocPage | null>();
export async function preloadPage(route: string) {
  if (!loaded.has(route)) loaded.set(route, await loadPage(route));
}

function usePage(route: string) {
  const [, update] = React.useReducer((count: number) => count + 1, 0);
  const [failed, setFailed] = React.useState(false);
  React.useEffect(() => {
    setFailed(false);
    if (route) preloadPage(route).then(update, () => setFailed(true));
  }, [route]);
  return { page: loaded.get(route), failed };
}

export function DocsPage({ route }: { route: string }) {
  const { page, failed } = usePage(route);
  const title = page?.title ?? (route ? '' : 'Docs');

  React.useEffect(() => {
    if (title) document.title = `${title} · Pubmote`;
    const id = decodeURIComponent(location.hash.slice(1));
    if (id) document.getElementById(id)?.scrollIntoView();
  }, [title]);

  return (
    <div className="flex min-h-screen flex-col">
      <SiteHeader section="Docs">
        <a href="/" className="btn btn-sm">
          Firmware tool
        </a>
      </SiteHeader>

      <div className="mx-auto grid w-full max-w-[1400px] flex-1 grid-cols-1 gap-x-10 px-4 pt-5 sm:px-6 lg:grid-cols-[240px_minmax(0,1fr)] xl:grid-cols-[240px_minmax(0,1fr)_200px]">
        <Navigation route={route} />
        <main className="min-w-0">
          {!route ? (
            <Overview />
          ) : page ? (
            <Article page={page} />
          ) : failed ? (
            <Message title="This page did not load">
              Check your connection and{' '}
              <button type="button" className="link" onClick={() => location.reload()}>
                try again
              </button>
              .
            </Message>
          ) : (
            page === null && (
              <Message title="There is no such page">
                Look in the list, or search all <a href="/docs/">docs</a>.
              </Message>
            )
          )}
        </main>
        {page && <OnThisPage page={page} />}
      </div>
      <Footer />
    </div>
  );
}

function Message({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="doc" role="status">
      <h1>{title}</h1>
      <p>{children}</p>
    </div>
  );
}

function Navigation({ route }: { route: string }) {
  const [open, setOpen] = React.useState(false);
  React.useEffect(() => setOpen(false), [route]);
  const current = pages.find((page) => page.route === route);

  return (
    <div className="lg:sticky lg:top-[76px] lg:max-h-[calc(100vh-76px)] lg:self-start lg:overflow-y-auto lg:pb-6">
      <DocsSearch />
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-controls="docs-navigation"
        className="btn mt-2 w-full justify-between lg:hidden"
      >
        {current?.title ?? 'All pages'}
        <ChevronDown
          aria-hidden
          className={cn('h-4 w-4 text-dim transition-transform', open && 'rotate-180')}
        />
      </button>
      <nav
        id="docs-navigation"
        aria-label="Docs"
        className={cn('mt-4 space-y-5 text-sm lg:block', !open && 'hidden')}
      >
        {groups.map((group) => (
          <div key={group}>
            <p className="mb-1 px-2.5 text-xs font-semibold text-muted">{group}</p>
            <ul>
              {pages
                .filter((page) => page.group === group)
                .map((page) => (
                  <li key={page.route}>
                    <a
                      href={docUrl(page.route)}
                      aria-current={page.route === route ? 'page' : undefined}
                      className="block rounded-md px-2.5 py-1.5 text-dim transition-colors hover:bg-raised hover:text-ink aria-[current]:bg-accent-soft aria-[current]:font-medium aria-[current]:text-accent-text"
                    >
                      {page.title}
                    </a>
                  </li>
                ))}
            </ul>
          </div>
        ))}
      </nav>
    </div>
  );
}

function Overview() {
  return (
    <div className="mt-6 lg:mt-0">
      <h1 className="text-3xl">Docs</h1>
      <p className="mt-2 text-dim">Set up, use and build a Pubmote remote.</p>
      {groups.map((group) => (
        <section key={group} className="mt-8">
          <h2 className="text-lg">{group}</h2>
          <ul className="mt-3 grid gap-3 sm:grid-cols-2">
            {pages
              .filter((page) => page.group === group)
              .map((page) => (
                <li key={page.route}>
                  <a
                    href={docUrl(page.route)}
                    className="card block h-full p-4 transition-colors hover:border-control"
                  >
                    <span className="font-semibold text-ink">{page.title}</span>
                    <span className="mt-1 block text-sm text-dim">{page.description}</span>
                  </a>
                </li>
              ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

function Article({ page }: { page: DocPage }) {
  const index = pages.findIndex(({ route }) => route === page.route);
  const [previous, next] = [pages[index - 1], pages[index + 1]];

  return (
    <>
      <article className="doc">
        <h1>{page.title}</h1>
        {/* From the Markdown files of this repository. The build turns HTML in them into text. */}
        <div dangerouslySetInnerHTML={{ __html: page.html }} />
      </article>
      <a
        href={`https://github.com/techfoundrynz/Pubmote/edit/master/${page.source}`}
        target="_blank"
        rel="noopener noreferrer"
        className="mt-10 inline-flex items-center gap-1.5 text-sm text-dim transition-colors hover:text-ink"
      >
        <Pencil aria-hidden className="h-3.5 w-3.5" />
        Edit this page on GitHub
      </a>
      <nav aria-label="Next pages" className="mt-4 grid gap-3 sm:grid-cols-2">
        {previous ? (
          <a href={docUrl(previous.route)} className="btn justify-start gap-3 py-3">
            <ArrowLeft aria-hidden className="h-4 w-4 flex-shrink-0 text-dim" />
            {previous.title}
          </a>
        ) : (
          <span className="hidden sm:block" />
        )}
        {next && (
          <a href={docUrl(next.route)} className="btn justify-end gap-3 py-3">
            {next.title}
            <ArrowRight aria-hidden className="h-4 w-4 flex-shrink-0 text-dim" />
          </a>
        )}
      </nav>
    </>
  );
}

function OnThisPage({ page }: { page: DocPage }) {
  const [current, setCurrent] = React.useState('');
  React.useEffect(() => {
    // The last heading above the upper third of the window.
    const update = () => {
      const passed = page.headings.filter(
        ({ id }) =>
          (document.getElementById(id)?.getBoundingClientRect().top ?? Infinity) <
          window.innerHeight / 3,
      );
      setCurrent(passed.at(-1)?.id ?? '');
    };
    update();
    window.addEventListener('scroll', update, { passive: true });
    return () => window.removeEventListener('scroll', update);
  }, [page]);

  if (page.headings.length < 2) return null;
  return (
    <nav
      aria-label="On this page"
      className="sticky top-[76px] hidden max-h-[calc(100vh-76px)] self-start overflow-y-auto pb-6 text-sm xl:block"
    >
      <p className="mb-2 text-xs font-semibold text-muted">On this page</p>
      <ul className="border-l border-line">
        {page.headings.map(({ id, title, level }) => (
          <li key={id}>
            <a
              href={`#${id}`}
              aria-current={id === current ? 'location' : undefined}
              className={cn(
                '-ml-px block border-l border-transparent py-1 pl-3 text-dim transition-colors hover:text-ink aria-[current]:border-accent-text aria-[current]:text-accent-text',
                level > 2 && 'pl-6',
              )}
            >
              {title}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}
