import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { Site } from './Site';
import './index.css';
import { ThemeProvider } from './context/ThemeContext';
import { preloadPage } from './components/DocsPage';
import { docsRoute } from './utils/route';

const render = () =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <ThemeProvider>
        <Site />
      </ThemeProvider>
    </StrictMode>,
  );

// The file of a guide already has its text. It stays until the page can show the same.
const route = docsRoute(location.pathname);
if (route) preloadPage(route).then(render, render);
else render();
