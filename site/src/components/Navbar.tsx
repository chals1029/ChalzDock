import { useEffect, useState } from 'react';
import { Download, Moon, Star, Sun } from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import type { GitHubStats } from '../hooks/useGitHubStats';
import type { Theme } from '../hooks/useTheme';
import { ScrollProgressBeam } from './MotionPrimitives';

const NAV_LINKS = [
  { href: '#island', label: 'Features', external: false },
  { href: '#optimization', label: 'Performance', external: false },
  { href: '#architecture', label: 'Architecture', external: false },
  { href: '#features', label: 'Tools', external: false },
  { href: WINDOWS_RELEASE.repoUrl, label: 'GitHub', external: true },
] as const;

export interface NavbarProps {
  stats: GitHubStats;
  theme: Theme;
  onToggleTheme: (origin?: { x: number; y: number }) => void;
}

export function Navbar({ stats, theme, onToggleTheme }: NavbarProps) {
  const [scrolled, setScrolled] = useState(false);
  const isLight = theme === 'light';

  useEffect(() => {
    const onScroll = () => {
      setScrolled(window.scrollY >= 24);
    };
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  return (
    <header
      className={`fixed inset-x-0 top-0 z-50 border-b transition-[background-color,border-color] duration-[180ms] ease-[cubic-bezier(0.23,1,0.32,1)] ${
        scrolled
          ? 'border-[var(--rim-hairline)] bg-[var(--bg-nav-scrolled)] backdrop-blur-xl'
          : 'border-transparent bg-transparent'
      }`}
    >
      <ScrollProgressBeam className="absolute inset-x-0 top-0 z-50" />

      <nav
        aria-label="Primary Navigation"
        className="mx-auto flex h-16 max-w-6xl items-center justify-between gap-4 px-4 sm:px-6"
      >
        <a
          href="#top"
          className="flex shrink-0 items-center gap-2.5 rounded-lg py-1 text-[15px] font-semibold tracking-[-0.02em] text-[var(--ink-primary)] transition-opacity duration-150 hover:opacity-90"
        >
          <img
            src="/brand/logo.png"
            alt="ChalzDock"
            width={30}
            height={30}
            className="h-[30px] w-[30px] rounded-[8px] object-cover shadow-[var(--shadow-logo-nav)]"
          />
          <span>ChalzDock</span>
        </a>

        <div className="hidden items-center gap-1 md:flex">
          {NAV_LINKS.map((link) => (
            <a
              key={link.label}
              href={link.href}
              target={link.external ? '_blank' : undefined}
              rel={link.external ? 'noopener noreferrer' : undefined}
              className="rounded-full px-3.5 py-1.5 text-[13px] font-medium text-[var(--ink-muted)] transition-[background-color,color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-[var(--bg-pill-hover)] hover:text-[var(--ink-primary)]"
            >
              {link.label}
            </a>
          ))}

          <a
            href={WINDOWS_RELEASE.repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            aria-label={`ChalzDock has ${stats.stars} GitHub stars — view repository`}
            title={stats.live ? 'Live GitHub Stars' : 'GitHub Stars'}
            className="font-mono-tabular press nav-stars ml-0.5 inline-flex h-9 items-center gap-1.5 rounded-full border border-[var(--rim-control)] bg-[var(--bg-glass-btn)] px-3 text-xs font-medium text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-pill-hover-strong)] hover:text-[var(--ink-primary)]"
          >
            <Star className="h-3 w-3 shrink-0 fill-current text-current" aria-hidden="true" />
            <span>{stats.stars.toLocaleString('en-US')}</span>
          </a>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <button
            type="button"
            onClick={(e) =>
              // `detail` is 0 for keyboard activation, which switches without the reveal.
              onToggleTheme(e.detail > 0 ? { x: e.clientX, y: e.clientY } : undefined)
            }
            aria-label="Light mode"
            aria-pressed={isLight}
            title="Toggle light mode"
            className="press relative inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full border border-[var(--rim-control)] bg-[var(--bg-glass-btn)] text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-pill-hover-strong)] hover:text-[var(--ink-primary)]"
          >
            <span className="icon-swap" data-show={isLight}>
              <Moon className="h-4 w-4" aria-hidden="true" />
            </span>
            <span className="icon-swap" data-show={!isLight}>
              <Sun className="h-4 w-4" aria-hidden="true" />
            </span>
          </button>

          <a
            href={WINDOWS_RELEASE.downloadUrl}
            download={WINDOWS_RELEASE.fileName}
            className="press inline-flex h-9 shrink-0 items-center gap-1.5 rounded-full bg-[var(--cta-primary-bg)] px-4 text-[13px] font-semibold text-[var(--cta-primary-ink)] shadow-[var(--cta-nav-shadow)] hover:bg-[var(--cta-primary-bg-hover)]"
          >
            <Download className="h-3.5 w-3.5 shrink-0 stroke-[2.25]" aria-hidden="true" />
            <span className="whitespace-nowrap">Download</span>
          </a>
        </div>
      </nav>
    </header>
  );
}
