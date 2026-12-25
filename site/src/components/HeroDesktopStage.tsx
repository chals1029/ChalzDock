import { Download, Github } from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import type { GitHubStats } from '../hooks/useGitHubStats';
import { IslandStage } from './IslandStage';
import { MagneticButton, WordRise } from './MotionPrimitives';

export interface HeroDesktopStageProps {
  stats: GitHubStats;
}

export function HeroDesktopStage({ stats }: HeroDesktopStageProps) {
  const metrics = [
    { label: 'Stars', value: stats.stars.toLocaleString('en-US'), href: WINDOWS_RELEASE.repoUrl },
    {
      label: 'Downloads',
      value: `${stats.downloads.toLocaleString('en-US')}+`,
      href: WINDOWS_RELEASE.releasesUrl,
    },
    { label: 'Version', value: WINDOWS_RELEASE.version, href: WINDOWS_RELEASE.releaseUrl },
  ];

  return (
    <section id="top" className="relative mx-auto max-w-6xl px-4 pb-16 pt-24 sm:px-6 sm:pb-20">
      <div className="hero-copy mx-auto max-w-4xl text-center">
        <WordRise
          text="One of the best, most optimized Windows docks ever built."
          baseDelayMs={60}
          className="text-balance text-[clamp(2.2rem,5vw,4.1rem)] font-bold leading-[1] tracking-[-0.04em] text-[var(--ink-primary)]"
        />

        <p
          className="rise mx-auto mt-4 max-w-xl text-pretty text-[15px] leading-relaxed text-[var(--ink-muted)] sm:text-[17px]"
          style={{ animationDelay: '260ms' }}
        >
          A dock and Dynamic Island in one {WINDOWS_RELEASE.sizeLabel} Rust EXE. Free and open
          source for Windows 10 and 11.
        </p>

        <div
          className="rise mt-6 flex flex-wrap items-center justify-center gap-2.5"
          style={{ animationDelay: '340ms' }}
        >
          <MagneticButton>
            <a
              href={WINDOWS_RELEASE.downloadUrl}
              download={WINDOWS_RELEASE.fileName}
              className="press inline-flex items-center gap-2 rounded-full bg-[var(--cta-primary-bg)] px-5 py-2.5 text-sm font-semibold text-[var(--cta-primary-ink)] shadow-[var(--cta-primary-shadow)] hover:bg-[var(--cta-primary-bg-hover)]"
            >
              <Download className="h-4 w-4 stroke-[2.3]" aria-hidden="true" />
              <span>Download for Windows</span>
            </a>
          </MagneticButton>
          <a
            href={WINDOWS_RELEASE.repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="press inline-flex items-center gap-2 rounded-full border border-[var(--rim-cta)] bg-[var(--bg-pill-subtle)] px-4 py-2.5 text-sm font-medium text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-pill-hover)]"
          >
            <Github className="h-4 w-4" aria-hidden="true" />
            <span>GitHub</span>
          </a>
        </div>
      </div>

      <div className="rise mt-9" style={{ animationDelay: '300ms' }}>
        <IslandStage />
      </div>

      <div
        aria-label="GitHub project numbers"
        role="group"
        className="hero-metrics mx-auto mt-10 grid max-w-xl grid-cols-3"
      >
        {metrics.map((metric) => (
          <a
            key={metric.label}
            href={metric.href}
            target="_blank"
            rel="noopener noreferrer"
            className="press group flex flex-col items-center rounded-2xl px-3 py-3 hover:bg-[var(--bg-row-hover)]"
          >
            <span className="text-xl font-semibold tabular-nums tracking-[-0.03em] text-[var(--ink-primary)] sm:text-2xl">
              {metric.value}
            </span>
            <span className="mt-0.5 text-xs text-[var(--ink-metric-label)]">{metric.label}</span>
          </a>
        ))}
      </div>
    </section>
  );
}
