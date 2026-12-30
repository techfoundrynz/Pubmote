import { BookOpen } from 'lucide-react';
import { SiDiscord, SiGithub } from '@icons-pack/react-simple-icons';
import { QUICK_START_URL } from '../utils/links';

const LINKS = [
  { icon: BookOpen, label: 'Quick start guide', url: QUICK_START_URL },
  { icon: SiGithub, label: 'Pubmote', url: 'https://github.com/techfoundrynz/Pubmote' },
  {
    icon: SiGithub,
    label: 'Float Accessories',
    url: 'https://github.com/techfoundrynz/express_accessories',
  },
  { icon: SiDiscord, label: 'Pubmote on PubWheel Discord', url: 'https://discord.gg/7hTnbgPfKt' },
];

export function Footer() {
  return (
    <footer className="mt-16 border-t border-line py-6">
      <ul className="flex flex-wrap gap-x-8 gap-y-3 text-sm">
        {LINKS.map(({ icon: Icon, label, url }) => (
          <li key={url}>
            <a
              href={url}
              target="_blank"
              rel="noopener noreferrer"
              className="flex items-center gap-2 text-dim hover:text-ink hover:underline"
            >
              <Icon aria-hidden className="h-4 w-4" />
              {label}
              {Icon === SiGithub && <span className="sr-only"> on GitHub</span>}
            </a>
          </li>
        ))}
      </ul>
    </footer>
  );
}
