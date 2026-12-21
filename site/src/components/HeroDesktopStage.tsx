import { motion, useReducedMotion } from 'motion/react';
import { Download, Github } from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import type { GitHubStats } from '../hooks/useGitHubStats';
import { REDUCED_INSTANT } from '../lib/motionTokens';
import { BlurTextReveal, MagneticButton, NumberTicker } from './MotionPrimitives';

const HERO_REVEAL_EASE = [0.16, 1, 0.3, 1] as const;

export interface HeroDesktopStageProps {
  stats: GitHubStats;
}

export function HeroDesktopStage({ stats }: HeroDesktopStageProps) {
  const prefersReduced = useReducedMotion() ?? false;

  const communityMetrics = [
    {
      label: 'Stars',
      value: stats.stars,
      suffix: '',
      href: WINDOWS_RELEASE.repoUrl,
    },
    {
      label: 'Downloads',
      value: stats.downloads,
      suffix: '+',
      href: WINDOWS_RELEASE.releasesUrl,
    },
  ] as const;

  return (
    <section
      id="top"
      className="relative mx-auto max-w-6xl px-4 pb-16 pt-24 sm:px-6 sm:pb-20 sm:pt-28"
    >
      {/* Above-the-Fold Editorial Header */}
      <div className="mx-auto max-w-4xl text-center">
        {/* Decoration: fades in place with headline */}
        <motion.div
          initial={prefersReduced ? false : { opacity: 0 }}
          animate={{ opacity: 1 }}
          transition={prefersReduced ? REDUCED_INSTANT : { duration: 0.36, ease: HERO_REVEAL_EASE }}
          className="mb-5 inline-flex items-center gap-2 rounded-full border border-[var(--rim-subtle)] bg-[var(--bg-pill-subtle)] px-3 py-1 shadow-[var(--shadow-glass-btn)]"
        >
          <span className="h-1.5 w-1.5 rounded-full bg-[var(--ink-platinum)]" />
          <span className="font-mono-tabular text-[11px] font-medium tracking-wide text-[var(--ink-badge)]">
            Windows 10 &amp; 11 · {WINDOWS_RELEASE.version}
          </span>
        </motion.div>

        {/* Lead: Choreographed word-by-word blur reveal */}
        <BlurTextReveal
          as="h1"
          text="One of the best, most optimized Windows docks ever built."
          baseDelay={0.04}
          staggerMs={42}
          className="text-balance font-bold leading-[0.98] tracking-[-0.04em] text-[var(--ink-primary)]"
          style={{ fontSize: 'clamp(2.35rem, 5.4vw, 4.75rem)' }}
        />

        {/* Support: Subcopy overlaps headline settle */}
        <motion.p
          initial={prefersReduced ? false : { opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0 }}
          transition={
            prefersReduced
              ? REDUCED_INSTANT
              : { duration: 0.42, delay: 0.2, ease: HERO_REVEAL_EASE }
          }
          className="mx-auto mt-5 max-w-xl text-pretty text-[15px] leading-relaxed text-[var(--ink-muted)] sm:text-[17px]"
        >
          {WINDOWS_RELEASE.sizeLabel} Rust EXE · Direct3D 11 · Dynamic Island
        </motion.p>

        {/* Support: Minimal Primary CTAs */}
        <motion.div
          initial={prefersReduced ? false : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={
            prefersReduced
              ? REDUCED_INSTANT
              : { duration: 0.42, delay: 0.28, ease: HERO_REVEAL_EASE }
          }
          className="mt-7 flex flex-wrap items-center justify-center gap-2.5"
        >
          <MagneticButton>
            <a
              href={WINDOWS_RELEASE.downloadUrl}
              download={WINDOWS_RELEASE.fileName}
              className="inline-flex items-center gap-2 rounded-full bg-[var(--cta-primary-bg)] px-5 py-2.5 text-sm font-semibold text-[var(--cta-primary-ink)] shadow-[var(--cta-primary-shadow)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-[var(--cta-primary-bg-hover)] motion-safe:active:scale-[0.97]"
            >
              <Download className="h-4 w-4 stroke-[2.3]" />
              <span>Download for Windows</span>
            </a>
          </MagneticButton>

          <a
            href={WINDOWS_RELEASE.repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-2 rounded-full border border-[var(--rim-cta)] bg-[var(--bg-pill-subtle)] px-4 py-2.5 text-sm font-medium text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-pill-hover)] motion-safe:active:scale-[0.97]"
          >
            <Github className="h-4 w-4" />
            <span>GitHub</span>
          </a>
        </motion.div>

        {/* Live GitHub Stats Strip (3-Column Centered) */}
        <motion.div
          initial={prefersReduced ? false : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={
            prefersReduced
              ? REDUCED_INSTANT
              : { duration: 0.42, delay: 0.34, ease: HERO_REVEAL_EASE }
          }
          aria-label="Live GitHub metrics"
          className="mx-auto mt-10 grid max-w-xl grid-cols-3 border-y border-[var(--rim-hairline)]"
        >
          {communityMetrics.map((metric) => (
            <a
              key={metric.label}
              href={metric.href}
              target="_blank"
              rel="noopener noreferrer"
              className="group flex flex-col items-center justify-center border-r border-[var(--rim-hairline)] px-3 py-3.5 transition-colors duration-150 hover:bg-[var(--bg-row-hover)]"
            >
              <NumberTicker
                value={metric.value}
                suffix={metric.suffix}
                className="text-lg font-semibold tracking-[-0.02em] text-[var(--ink-primary)] sm:text-xl"
              />
              <span className="mt-0.5 text-[11px] font-medium text-[var(--ink-metric-label)] transition-colors duration-150 group-hover:text-[var(--ink-secondary)]">
                {metric.label}
              </span>
            </a>
          ))}

          <a
            href={WINDOWS_RELEASE.releaseUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="group flex flex-col items-center justify-center px-3 py-3.5 transition-colors duration-150 hover:bg-[var(--bg-row-hover)]"
          >
            <span className="font-mono-tabular text-lg font-semibold tracking-[-0.02em] text-[var(--ink-primary)] sm:text-xl">
              {WINDOWS_RELEASE.version}
            </span>
            <span className="mt-0.5 text-[11px] font-medium text-[var(--ink-metric-label)] transition-colors duration-150 group-hover:text-[var(--ink-secondary)]">
              Version
            </span>
          </a>
        </motion.div>
      </div>
    </section>
  );
}
