import { Sun, Moon } from 'lucide-react';
import { useTheme } from '../context/ThemeContext';

const Header = () => {
  const { theme, toggleTheme } = useTheme();
  const label = theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode';

  return (
    <header className="flex items-center justify-between py-5">
      <h1 className="flex flex-wrap items-baseline gap-x-3">
        <span className="text-3xl leading-none">
          <span className="text-[var(--brand)]">pub</span>mote
        </span>
        <span className="text-base text-dim">firmware tool</span>
      </h1>
      <button
        type="button"
        onClick={toggleTheme}
        title={label}
        aria-label={label}
        className="rounded-md p-2.5 text-dim hover:bg-raised hover:text-ink"
      >
        {theme === 'dark' ? <Sun className="h-5 w-5" /> : <Moon className="h-5 w-5" />}
      </button>
    </header>
  );
};

export default Header;
