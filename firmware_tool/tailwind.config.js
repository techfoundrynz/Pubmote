/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{js,ts,jsx,tsx}'],
  theme: {
    extend: {
      // Values are in src/index.css, one set for each theme
      colors: Object.fromEntries(
        [
          'page',
          'surface',
          'raised',
          'line',
          'control',
          'ink',
          'dim',
          'accent',
          'accent-hover',
          'on-accent',
          'ok',
          'warn',
          'bad',
          'on-bad',
        ].map((name) => [name, `var(--${name})`]),
      ),
      fontFamily: {
        display: ['Saira', 'system-ui', 'sans-serif'],
      },
    },
  },
  plugins: [],
};
