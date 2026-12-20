import { useEffect, useState } from 'react';
import { Download, Star } from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import type { GitHubStats } from '../hooks/useGitHubStats';
import { ScrollProgressBeam } from './MotionPrimitives';

const NAV_LINKS = [
  { href: '#island', label: 'Island', external: false },
  { href: '#optimization', label: 'Optimization', external: false },
  { href: '#features', label: 'Features', external: false },
  { href: WINDOWS_RELEASE.repoUrl, label: 'GitHub', external: true },
] as const;

export interface NavbarProps {
  stats: GitHubStats;
}

export function Navbar({ stats }: NavbarProps) {
  const [scrolled, setScrolled] = useState(false);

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
          ? 'border-white/[0.08] bg-[rgba(8,9,11,0.82)] backdrop-blur-xl'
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
          className="flex shrink-0 items-center gap-2.5 rounded-lg py-1 text-[15px] font-semibold tracking-[-0.02em] text-[#F4F4F5] transition-opacity duration-150 hover:opacity-90"
        >
          <img
            src="/brand/logo.png"
            alt="ChalzDock"
            width={30}
            height={30}
            className="h-[30px] w-[30px] rounded-[8px] object-cover shadow-[0_6px_18px_rgba(0,0,0,0.55)]"
          />
          <span>ChalzDock</span>
          <span className="font-mono-tabular hidden rounded-full border border-white/[0.09] bg-white/[0.04] px-2 py-0.5 text-[10px] font-medium text-[#9EA3B0] sm:inline-block">
            {WINDOWS_RELEASE.version}
          </span>
        </a>

        <div className="hidden items-center gap-1 md:flex">
          {NAV_LINKS.map((link) => (
            <a
              key={link.label}
              href={link.href}
              target={link.external ? '_blank' : undefined}
              rel={link.external ? 'noopener noreferrer' : undefined}
              className="rounded-full px-3.5 py-1.5 text-[13px] font-medium text-[#9EA3B0] transition-[background-color,color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white/[0.06] hover:text-[#F4F4F5]"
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
            className="font-mono-tabular ml-0.5 inline-flex items-center gap-1.5 rounded-full border border-white/[0.11] bg-white/[0.04] px-2.5 py-1 text-[11px] font-medium text-[#E4E4E7] transition-[background-color,border-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-white/[0.09] hover:text-white motion-safe:active:scale-[0.97]"
          >
            <Star className="h-3 w-3 shrink-0 fill-[#E4E4E7] text-[#E4E4E7]" aria-hidden="true" />
            <span>{stats.stars.toLocaleString('en-US')}</span>
          </a>
        </div>

        <a
          href={WINDOWS_RELEASE.downloadUrl}
          download={WINDOWS_RELEASE.fileName}
          className="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-[#E4E4E7] px-3.5 py-1.5 text-xs font-semibold text-[#08090B] shadow-[0_8px_24px_rgba(0,0,0,0.42)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.97]"
        >
          <Download className="h-3.5 w-3.5 shrink-0 stroke-[2.25]" />
          <span className="whitespace-nowrap">Download {WINDOWS_RELEASE.version}</span>
        </a>
      </nav>
    </header>
  );
}
