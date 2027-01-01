import { tanstackStart } from '@tanstack/react-start/plugin/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { docsPlugin, readCatalog } from './plugins/docs';

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [
    docsPlugin(),
    tanstackStart({
      prerender: {
        enabled: true,
        crawlLinks: false,
        autoStaticPathsDiscovery: false,
        failOnError: true,
      },
      pages: [
        { path: '/' },
        { path: '/docs/' },
        ...readCatalog().map(({ route }) => ({ path: `/docs/${route}/` })),
      ],
    }),
    react(),
  ],
});
