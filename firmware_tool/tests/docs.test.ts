import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { compileAll, compileDoc, headingId, readCatalog, rewriteLink } from '../plugins/docs';
import { searchDocs } from '../src/utils/docsSearch';
import { isSitePath } from '../src/utils/links';

const ROOT = resolve(__dirname, '../..');
const catalog = readCatalog();
const docs = compileAll();

describe('the guides of the repository', () => {
  it('has every file of docs in the catalog, once', () => {
    const files = readdirSync(resolve(ROOT, 'docs'), { recursive: true, encoding: 'utf8' })
      .filter((name) => name.endsWith('.md'))
      .map((name) => 'docs/' + name.replace(/\\/g, '/'));
    expect(catalog.map(({ source }) => source).sort()).toEqual(files.sort());
    expect(new Set(catalog.map(({ route }) => route)).size).toBe(catalog.length);
  });

  it('has no link that leads nowhere', () => {
    const broken: string[] = [];
    for (const { page } of docs) {
      for (const [, href] of page.html.matchAll(/ href="([^"]+)"/g)) {
        const [path, id] = href.split('#');
        const file = path.split('/blob/master/')[1];
        if (path.startsWith('https:')) {
          if (file && path.includes('techfoundrynz/Pubmote/') && !existsSync(resolve(ROOT, file)))
            broken.push(`${page.source}: ${href}`);
          continue;
        }
        const target = path ? docs.find((doc) => path === `/docs/${doc.page.route}/`) : { page };
        if (!target || (id && !target.page.html.includes(` id="${id}"`)))
          broken.push(`${page.source}: ${href}`);
      }
    }
    expect(broken).toEqual([]);
  });

  it('keeps the address that the QR code leads to', () => {
    const redirect = readFileSync(resolve(ROOT, 'firmware_tool/public/START.html'), 'utf8');
    expect(redirect).toContain('url=/docs/getting-started/"');
    expect(catalog.map(({ route }) => route)).toContain('getting-started');
  });
});

describe('a page', () => {
  const meta = {
    source: 'docs/a.md',
    route: 'a',
    title: 'A',
    group: 'G',
    description: '',
  };
  const list = [meta, { ...meta, source: 'docs/builds/b.md', route: 'builds/b' }];

  it('leads to other pages here, and to all else on GitHub', () => {
    const github = 'https://github.com/techfoundrynz/Pubmote/blob/master/';
    expect(rewriteLink('builds/b.md#parts', 'docs/a.md', list)).toBe('/docs/builds/b/#parts');
    expect(rewriteLink('../a.md', 'docs/builds/b.md', list)).toBe('/docs/a/');
    expect(rewriteLink('/README.md#x', 'docs/a.md', list)).toBe(github + 'README.md#x');
    expect(rewriteLink('../api/README.md', 'docs/a.md', list)).toBe(github + 'api/README.md');
    expect(rewriteLink('#here', 'docs/a.md', list)).toBe('#here');
    expect(rewriteLink('https://a.b/c.md', 'docs/a.md', list)).toBe('https://a.b/c.md');
  });

  it('names headings like GitHub', () => {
    const used = new Set<string>();
    expect(headingId('Wi-Fi, updates & `settings`', used)).toBe('wi-fi-updates--settings');
    expect(headingId('Tests', used)).toBe('tests');
    expect(headingId('Tests', used)).toBe('tests-1');
  });

  it('shows HTML in Markdown as text', () => {
    const { page } = compileDoc(
      meta,
      list,
      '# Old title\n\n<script>alert(1)</script>\n\n## B `c`\n\nd',
    );
    expect(page.html).not.toContain('<script>');
    expect(page.html).not.toContain('Old title');
    expect(page.headings).toEqual([{ id: 'b-c', title: 'B c', level: 2 }]);
  });

  it('shows the notes of GitHub', () => {
    const { page, sections } = compileDoc(meta, list, '> [!NOTE]\n> Read this.');
    expect(page.html).toMatch(/<p><strong>Note<\/strong><br>\s*Read this\.<\/p>/);
    expect(sections[0].text).toBe('Read this.');
  });

  it('opens inside the website', () => {
    for (const path of ['/', '/docs', '/docs/', '/docs/builds/b/'])
      expect(isSitePath(path)).toBe(true);
    for (const path of ['/simulator/', '/docsets/', '/docs/images/a.png'])
      expect(isSitePath(path)).toBe(false);
  });
});

describe('the search', () => {
  const pages = [{ source: '', route: 'power', title: 'Power', group: '', description: '' }];
  const index = [
    {
      route: 'power',
      sections: [
        { id: '', title: 'Power', text: 'All about it.' },
        { id: 'sleep', title: 'Sleep', text: 'The remote sleeps after five minutes.' },
        { id: 'led', title: 'LED', text: 'It is dark in sleep.' },
      ],
    },
  ];
  const find = (query: string) => searchDocs(query, pages, index).map(({ url }) => url);

  it('finds sections, with titles first', () => {
    expect(find('sleep')).toEqual(['/docs/power/#sleep', '/docs/power/#led']);
    expect(find('power')).toEqual(['/docs/power/']);
    expect(find('power five')).toEqual(['/docs/power/#sleep']);
    expect(find('nothing')).toEqual([]);
    expect(find(' ')).toEqual([]);
  });

  it('finds the pairing in the real guides', () => {
    const real = docs.map(({ page, sections }) => ({ route: page.route, sections }));
    expect(searchDocs('pair', catalog, real)[0].url).toMatch(/^\/docs\/getting-started\/#pair/);
  });
});
