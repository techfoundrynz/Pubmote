import { useSyncExternalStore } from 'react';

const listeners = new Set<() => void>();
const subscribe = (onChange: () => void) => {
  listeners.add(onChange);
  return () => listeners.delete(onChange);
};
const current = () => (document.documentElement.classList.contains('light') ? 'light' : 'dark');

function toggleTheme() {
  const theme = current() === 'dark' ? 'light' : 'dark';
  document.documentElement.classList.remove('light', 'dark');
  document.documentElement.classList.add(theme);
  localStorage.setItem('theme', theme);
  listeners.forEach((listener) => listener());
}

/** A script in `__root.tsx` sets the theme when the page opens. */
export const useTheme = () => ({
  theme: useSyncExternalStore(subscribe, current, () => 'dark' as const),
  toggleTheme,
});
