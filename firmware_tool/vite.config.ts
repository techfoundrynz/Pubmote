import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { docsPlugin } from './plugins/docs';

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [react(), docsPlugin()],
  // Only needed if hosted without custom domain
  // base: '/PubRemote/',
  optimizeDeps: {
    exclude: ['lucide-react'],
  },
});
