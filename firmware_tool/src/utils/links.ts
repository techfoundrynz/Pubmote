export const QUICK_START_URL = '/docs/getting-started/';
export const NEW_ISSUE_URL = 'https://github.com/techfoundrynz/Pubmote/issues/new';

export const docUrl = (route: string) => `/docs/${route}/`;

/** The tool and the guides. Other addresses, such as `/simulator/`, are websites of their own. */
export const isSitePath = (path: string) =>
  path === '/' || (/^\/docs(\/|$)/.test(path) && !path.startsWith('/docs/images/'));

export const docHead = (title: string, description: string, url: string) => ({
  meta: [{ title: `${title} · Pubmote` }, { name: 'description', content: description }],
  links: [{ rel: 'canonical', href: `https://pubmote.com${url}` }],
});
