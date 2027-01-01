import { createFileRoute } from '@tanstack/react-router';
import { Overview } from '../components/DocsPage';
import { docHead } from '../utils/links';

export const Route = createFileRoute('/docs/')({
  head: () => docHead('Docs', 'Set up, use and build a Pubmote remote.', '/docs/'),
  component: Overview,
});
