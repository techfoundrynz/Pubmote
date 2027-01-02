import { useSyncExternalStore } from 'react';

const listeners = new Set<() => void>();
const subscribe = (onChange: () => void) => {
  listeners.add(onChange);
  return () => listeners.delete(onChange);
};
const current = () => (document.documentElement.classList.contains('light') ? 'light' : 'dark');

/** Sets the theme on a page that has none. It also runs as a script of its own, so it uses nothing from outside. */
export function initTheme() {
  const { classList } = document.documentElement;
  if (classList.contains('light') || classList.contains('dark')) return;
  const light = matchMedia('(prefers-color-scheme: light)').matches;
  classList.add(localStorage.getItem('theme') ?? (light ? 'light' : 'dark'));
}

function toggleTheme() {
  const theme = current() === 'dark' ? 'light' : 'dark';
  document.documentElement.classList.remove('light', 'dark');
  document.documentElement.classList.add(theme);
  localStorage.setItem('theme', theme);
  listeners.forEach((listener) => listener());
}

export const useTheme = () => ({
  theme: useSyncExternalStore(subscribe, current, () => 'dark' as const),
  toggleTheme,
});
