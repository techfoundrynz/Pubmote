import { existsSync, readFileSync } from 'node:fs';
import { basename, posix, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import MarkdownIt from 'markdown-it';
import type { Plugin } from 'vite';
import type { DocMeta, DocPage, DocSection } from 'virtual:docs';

/** The guides of the repository as pages: which ones, and under which address, is in `docs.json`. */
const ROOT = resolve(fileURLToPath(new URL('../..', import.meta.url)));
const CATALOG = resolve(ROOT, 'firmware_tool/docs.json');
const GITHUB = 'https://github.com/techfoundrynz/Pubmote/blob/master/';
/** The QR code of the remotes leads here. It is on remotes for as long as they are in use, so it must not change. */
export const QR_PAGE = 'START';
const QR_TARGET = '/docs/getting-started/';

export const readCatalog = (): DocMeta[] => JSON.parse(readFileSync(CATALOG, 'utf8'));
export const docUrl = (route: string) => `/docs/${route}/`;
const file = (source: string) => resolve(ROOT, source);
const escape = (text: string) =>
  text.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!);

/** The first line of a note as GitHub writes it, for example `> [!IMPORTANT]`. */
const NOTE = /^\[!([A-Z]+)\]\s*/;

/** The same names as on GitHub, because the links in the guides must work there too. */
export function headingId(title: string, used: Set<string>): string {
  const name = title
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, '')
    .trim()
    .replace(/\s/g, '-');
  let id = name;
  for (let i = 1; used.has(id); i++) id = `${name}-${i}`;
  used.add(id);
  return id;
}

/** Where a link of a guide leads on the website: another guide, a picture, or a file on GitHub. */
export function rewriteLink(url: string, source: string, catalog: DocMeta[]): string {
  if (/^([a-z][a-z\d+.-]*:|\/\/|#)/i.test(url)) return url;
  const [, path, anchor] = /^([^?#]*)(.*)$/.exec(url)!;
  const target = path.startsWith('/')
    ? path.slice(1)
    : posix.join(posix.dirname(source), decodeURIComponent(path));
  const page = catalog.find((item) => item.source === target);
  return page ? docUrl(page.route) + anchor : GITHUB + target + anchor;
}

export interface CompiledDoc {
  page: DocPage;
  sections: DocSection[];
  /** Paths of the pictures, from the main folder of the repository. */
  images: string[];
}

export function compileDoc(meta: DocMeta, catalog: DocMeta[], markdown: string): CompiledDoc {
  const md = new MarkdownIt();
  const tokens = md.parse(markdown, {});
  const used = new Set<string>();
  const headings: DocPage['headings'] = [];
  const sections: DocSection[] = [{ id: '', title: meta.title, text: '' }];
  const images: string[] = [];

  // The title of the page is the one from the catalog.
  if (tokens[0]?.type === 'heading_open' && tokens[0].tag === 'h1') {
    headingId(tokens[1].content, used);
    tokens.splice(0, 3);
  }
  tokens.forEach((token, i) => {
    const plain = (token.children ?? [])
      .map((child) =>
        child.type === 'image' ? '' : /break/.test(child.type) ? ' ' : child.content,
      )
      .join('')
      .replace(NOTE, '');
    if (token.type === 'heading_open') {
      const title = tokens[i + 1].children!.map((child) => child.content).join('');
      const id = headingId(title, used);
      token.attrSet('id', id);
      const level = Number(token.tag.slice(1));
      if (level < 4) headings.push({ id, title, level });
      sections.push({ id, title, text: '' });
    } else if (token.type === 'inline' && tokens[i - 1]?.type !== 'heading_open') {
      sections[sections.length - 1].text += plain + ' ';
    } else if (token.type === 'fence' || token.type === 'code_block') {
      sections[sections.length - 1].text += token.content + ' ';
    }
    for (const child of token.children ?? []) {
      const note = child === token.children![0] && NOTE.exec(child.content);
      if (note) {
        child.type = 'html_inline';
        child.content = `<strong>${note[1][0]}${note[1].slice(1).toLowerCase()}</strong><br>`;
      }
      if (child.type === 'link_open') {
        const href = rewriteLink(String(child.attrGet('href')), meta.source, catalog);
        child.attrSet('href', href);
        // This page can hold the link to a remote, so other websites get a tab of their own.
        if (/^https?:/.test(href)) {
          child.attrSet('target', '_blank');
          child.attrSet('rel', 'noopener noreferrer');
        }
      }
      if (child.type === 'image') {
        const src = String(child.attrGet('src'));
        if (/^https?:/.test(src)) continue;
        const path = posix.join(posix.dirname(meta.source), src);
        if (!existsSync(file(path))) throw new Error(`${meta.source}: no picture ${src}`);
        images.push(path);
        child.attrSet('src', `/docs/images/${basename(path)}`);
        child.attrSet('loading', 'lazy');
      }
    }
  });
  md.renderer.rules.table_open = () => '<div class="doc-table" tabindex="0"><table>\n';
  md.renderer.rules.table_close = () => '</table></div>\n';
  const html = md.renderer.render(tokens, md.options, {});
  for (const section of sections) section.text = section.text.replace(/\s+/g, ' ').trim();
  return { page: { ...meta, html, headings }, sections, images };
}

export const compileAll = () => {
  const catalog = readCatalog();
  return catalog.map((meta) =>
    compileDoc(meta, catalog, readFileSync(file(meta.source), 'utf8').replace(/\r\n/g, '\n')),
  );
};

/** What a phone shows before the script is there, and what a search engine reads. */
function staticPage(shell: string, title: string, description: string, url: string, body: string) {
  return shell
    .replace(/<title>.*<\/title>/, () => `<title>${escape(title)}</title>`)
    .replace(
      '</head>',
      () =>
        `<meta name="description" content="${escape(description)}" />
    <link rel="canonical" href="https://pubmote.com${url}" />
  </head>`,
    )
    .replace(
      '<div id="root"></div>',
      () =>
        `<div id="root"><main class="doc-static"><article class="doc">${body}</article></main></div>`,
    );
}

const REDIRECT = `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <meta http-equiv="refresh" content="0; url=${QR_TARGET}" />
    <title>Pubmote</title>
  </head>
  <body><a href="${QR_TARGET}">Getting started with Pubmote</a></body>
</html>
`;

export function docsPlugin(): Plugin {
  const PAGES = '\0virtual:docs';
  const PAGE = '\0virtual:doc/';
  const SEARCH = '\0virtual:docs-search';
  let docs: CompiledDoc[] | undefined;
  const all = () => (docs ??= compileAll());

  return {
    name: 'pubmote-docs',
    enforce: 'post',
    resolveId(id) {
      if (id.startsWith('virtual:doc')) return '\0' + id;
    },
    load(id) {
      if (!id.startsWith('\0virtual:doc')) return;
      this.addWatchFile(CATALOG);
      if (id === PAGES) {
        const loaders = readCatalog()
          .map(
            ({ route }) =>
              `${JSON.stringify(route)}: () => import(${JSON.stringify('virtual:doc/' + route)})`,
          )
          .join(',\n');
        return `export const pages = ${JSON.stringify(readCatalog())};
const loaders = {${loaders}};
export const loadPage = async (route) => (Object.hasOwn(loaders, route) ? (await loaders[route]()).default : null);
export const loadSearch = async () => (await import('virtual:docs-search')).default;`;
      }
      if (id === SEARCH)
        return `export default ${JSON.stringify(all().map(({ page, sections }) => ({ route: page.route, sections })))}`;
      const doc = all().find(({ page }) => PAGE + page.route === id);
      if (doc) return `export default ${JSON.stringify(doc.page)}`;
    },

    generateBundle(_, bundle) {
      const index = bundle['index.html'];
      if (index?.type !== 'asset') throw new Error('index.html is not built yet');
      const shell = String(index.source);
      const emit = (fileName: string, source: string | Uint8Array) =>
        this.emitFile({ type: 'asset', fileName, source });

      const pictures = new Map<string, string>();
      for (const { page, images } of all()) {
        emit(
          `docs/${page.route}/index.html`,
          staticPage(
            shell,
            `${page.title} · Pubmote`,
            page.description,
            docUrl(page.route),
            `<h1>${escape(page.title)}</h1>\n${page.html}`,
          ),
        );
        for (const path of images) {
          const name = basename(path);
          if ((pictures.get(name) ?? path) !== path)
            throw new Error(`Two pictures have the name ${name}`);
          pictures.set(name, path);
        }
      }
      for (const [name, path] of pictures) emit(`docs/images/${name}`, readFileSync(file(path)));
      const list = all().map(
        ({ page }) =>
          `<li><a href="${docUrl(page.route)}">${escape(page.title)}</a>: ${escape(page.description)}</li>`,
      );
      emit(
        'docs/index.html',
        staticPage(
          shell,
          'Docs · Pubmote',
          'Set up, use and build a Pubmote remote.',
          '/docs/',
          `<h1>Docs</h1>\n<ul>${list.join('\n')}</ul>`,
        ),
      );
      emit(`${QR_PAGE}.html`, REDIRECT);
    },

    configureServer(server) {
      const watched = () => [CATALOG, ...readCatalog().map(({ source }) => file(source))];
      server.watcher.add(watched());
      server.watcher.on('change', (path) => {
        if (!watched().includes(resolve(path))) return;
        docs = undefined;
        server.moduleGraph.invalidateAll();
        server.ws.send({ type: 'full-reload' });
      });
      server.middlewares.use((request, response, next) => {
        const path = decodeURIComponent(request.url!.split('?')[0]);
        if (path === `/${QR_PAGE}`) {
          response.setHeader('Content-Type', 'text/html');
          return response.end(REDIRECT);
        }
        const image = all()
          .flatMap(({ images }) => images)
          .find((image) => path === `/docs/images/${basename(image)}`);
        if (image) return response.end(readFileSync(file(image)));
        next();
      });
    },
  };
}
