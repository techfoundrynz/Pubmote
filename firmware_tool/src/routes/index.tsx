import { createFileRoute } from '@tanstack/react-router';

/** The tool itself is in `__root.tsx`, because it stays open behind the guides. */
export const Route = createFileRoute('/')({
  loader: async () => {
    if (!import.meta.env.SSR) await import('../App');
  },
});
