/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{js,ts,jsx,tsx}'],
  theme: {
    extend: {
      // RGB channel triplets in src/index.css so Tailwind opacity modifiers (/25, /90) work.
      colors: Object.fromEntries(
        [
          'page',
          'surface',
          'inset',
          'raised',
          'terminal',
          'line',
          'line-strong',
          'control',
          'ink',
          'dim',
          'muted',
          'accent',
          'accent-hover',
          'accent-soft',
          'accent-text',
          'on-accent',
          'ok',
          'ok-soft',
          'warn',
          'warn-soft',
          'bad',
          'bad-soft',
          'on-bad',
        ].map((name) => [name, `rgb(var(--${name}) / <alpha-value>)`]),
      ),
      fontFamily: {
        sans: [
          'Inter',
          'ui-sans-serif',
          'system-ui',
          '-apple-system',
          'BlinkMacSystemFont',
          '"Segoe UI"',
          'Roboto',
          'sans-serif',
        ],
        display: ['Saira', 'ui-sans-serif', 'system-ui', 'sans-serif'],
      },
      boxShadow: {
        card: 'var(--shadow-card)',
        float: 'var(--shadow-float)',
      },
    },
  },
  plugins: [],
};
