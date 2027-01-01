import { createFileRoute } from '@tanstack/react-router';
import { DocsLayout } from '../components/DocsPage';

export const Route = createFileRoute('/docs')({
  component: DocsLayout,
});
