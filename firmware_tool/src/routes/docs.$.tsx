import { createFileRoute, notFound } from '@tanstack/react-router';
import { loadPage } from 'virtual:docs';
import { Article, LoadFailed, NoSuchPage } from '../components/DocsPage';
import { docHead, docUrl } from '../utils/links';

export const Route = createFileRoute('/docs/$')({
  loader: async ({ params }) => {
    const page = await loadPage(params._splat!.replace(/\/$/, ''));
    if (!page) throw notFound();
    return page;
  },
  head: ({ loaderData: page }) =>
    page ? docHead(page.title, page.description, docUrl(page.route)) : {},
  component: Guide,
  errorComponent: LoadFailed,
  notFoundComponent: NoSuchPage,
});

function Guide() {
  return <Article page={Route.useLoaderData()} />;
}
