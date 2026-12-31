import { BookOpen } from 'lucide-react';
import { SiGithub } from '@icons-pack/react-simple-icons';
import { QUICK_START_URL } from '../utils/links';

const LINKS = [
  { icon: BookOpen, label: 'Quick start guide', url: QUICK_START_URL },
  { icon: SiGithub, label: 'Pubmote', url: 'https://github.com/techfoundrynz/Pubmote' },
  {
    icon: SiGithub,
    label: 'Float Accessories',
    url: 'https://github.com/techfoundrynz/express_accessories',
  },
];

export function Footer() {
  return (
    <footer className="mt-10 border-t border-line py-5">
      <div className="mx-auto max-w-[1400px] px-4 text-sm sm:px-6">
        <ul className="flex flex-wrap items-center gap-x-6 gap-y-2">
          {LINKS.map(({ icon: Icon, label, url }) => (
            <li key={url}>
              <a
                href={url}
                {...(Icon === SiGithub && { target: '_blank', rel: 'noopener noreferrer' })}
                className="inline-flex items-center gap-1.5 text-dim transition-colors hover:text-ink"
              >
                <Icon aria-hidden className="h-3.5 w-3.5" />
                <span>{label}</span>
                {Icon === SiGithub && <span className="sr-only"> on GitHub</span>}
              </a>
            </li>
          ))}
        </ul>
      </div>
    </footer>
  );
}
