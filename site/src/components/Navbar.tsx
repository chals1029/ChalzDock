import { useEffect, useState } from 'react';
import { Download, Github } from 'lucide-react';
import { LINUX_RELEASE, WINDOWS_RELEASE, type PlatformId } from '../data/dockData';

const NAV_LINKS = [
  { href: '#stage', label: 'Stage' },
  { href: '#performance', label: 'Benchmarks' },
  { href: '#architecture', label: 'Engine' },
  { href: '#features', label: 'Modules' },
] as const;

interface NavbarProps {
  platform: PlatformId;
}

export function Navbar({ platform }: NavbarProps) {
  const [scrolled, setScrolled] = useState(false);

  useEffect(() => {
    const onScroll = () => {
      setScrolled(window.scrollY >= 24);
    };
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  const isWindows = platform === 'windows';
  const release = isWindows ? WINDOWS_RELEASE : LINUX_RELEASE;
  const ctaLabel = isWindows ? 'Download .exe' : 'Download .tar.gz';

  return (
    <header
      className={`fixed inset-x-0 top-0 z-50 border-b transition-[background-color,border-color] duration-[180ms] ease-[cubic-bezier(0.23,1,0.32,1)] ${
        scrolled
          ? 'border-white/[0.08] bg-[rgba(12,13,17,0.78)] backdrop-blur-md'
          : 'border-transparent bg-transparent'
      }`}
    >
      <nav
        aria-label="Primary Navigation"
        className="mx-auto flex h-16 max-w-6xl items-center justify-between gap-3 px-4 sm:px-6"
      >
        {/* Brand: 32px emblem + bold ChalzDock wordmark */}
        <a
          href="#top"
          className="flex shrink-0 items-center gap-2.5 rounded-lg py-1 text-[15px] font-bold tracking-tight text-[#F5F7FB] transition-opacity duration-150 hover:opacity-90"
        >
          <img
            src="/brand/logo.png"
            alt="ChalzDock"
            width={32}
            height={32}
            className="h-8 w-8 rounded-[9px] object-cover"
          />
          <span>ChalzDock</span>
        </a>

        {/* Center compact nav links */}
        <div className="hidden items-center gap-1 md:flex">
          {NAV_LINKS.map((link) => (
            <a
              key={link.href}
              href={link.href}
              className="rounded-full px-3.5 py-1.5 text-[13px] font-medium text-[#9EA3B0] transition-[background-color,color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white/[0.06] hover:text-[#F5F7FB]"
            >
              {link.label}
            </a>
          ))}
        </div>

        {/* Right: GitHub icon + Clean Platinum CTA pill matching active platform */}
        <div className="flex shrink-0 items-center gap-2">
          <a
            href={release.repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            aria-label={isWindows ? 'View ChalzDock on GitHub' : 'View ChalzDockLinux on GitHub'}
            title={isWindows ? 'ChalzDock on GitHub' : 'ChalzDockLinux on GitHub'}
            className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-white/10 bg-white/[0.04] text-[#9EA3B0] transition-[background-color,border-color,color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/20 hover:bg-white/[0.08] hover:text-[#F5F7FB] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#E4E4E7]"
          >
            <Github className="h-4 w-4" />
            <span className="sr-only">GitHub</span>
          </a>

          <a
            href={release.downloadUrl}
            download={release.fileName}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-[#E4E4E7] px-3.5 py-1.5 text-xs font-semibold text-[#08090B] shadow-[0_6px_20px_rgba(0,0,0,0.35)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.97]"
          >
            <Download className="h-3.5 w-3.5 shrink-0 stroke-[2.2]" />
            <span className="whitespace-nowrap">{ctaLabel}</span>
          </a>
        </div>
      </nav>
    </header>
  );
}
