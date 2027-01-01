import { createRouter } from '@tanstack/react-router';
import { routeTree } from './routeTree.gen';

const depth = (path: string) => path.split('/').filter(Boolean).length;

export const getRouter = () =>
  createRouter({
    routeTree,
    scrollRestoration: true,
    trailingSlash: 'always',
    defaultViewTransition: {
      // The page slides to the left, and back to the right when the address gets shorter.
      types: ({ fromLocation, toLocation }) => {
        if (!fromLocation || fromLocation.pathname === toLocation.pathname) return false;
        return [depth(toLocation.pathname) < depth(fromLocation.pathname) ? 'backward' : 'forward'];
      },
    },
  });

declare module '@tanstack/react-router' {
  interface Register {
    router: ReturnType<typeof getRouter>;
  }
}
