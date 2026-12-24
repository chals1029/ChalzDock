import { useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { Gauge, Package, RotateCcw } from 'lucide-react';
import {
  ARCH_SPEC_ROWS_ACTIVE,
  ARCH_SPEC_ROWS_IDLE,
  BENCHMARKS_ACTIVE,
  BENCHMARKS_IDLE,
  OPTIMIZATION_PILLARS,
} from '../data/dockData';
import {
  EASE_OUT_STRONG,
  RACE_ELECTRON_TRANSITION,
  RACE_WPF_TRANSITION,
  REDUCED_INSTANT,
  SPRING_MASCOT,
  SPRING_NODE,
  SPRING_RACE,
} from '../lib/motionTokens';
import { NumberTicker, SpotlightCard } from './MotionPrimitives';

// Non-uniform wave delays (shrinking gaps, capped well under 300ms)
const PILLAR_DELAYS = [0, 0.045, 0.085, 0.12, 0.15, 0.175] as const;

function renderPillarMetric(id: string, fallback: string) {
  switch (id) {
    case 'single-exe':
      return <NumberTicker value={4.38} decimals={2} suffix=" MiB" formatLocale={false} />;
    case 'adaptive-pacing':
      return <NumberTicker value={150} suffix="ms ↔ VSync" formatLocale={false} />;
    case 'lazy-reap':
      return <NumberTicker value={10} suffix="s Reap" formatLocale={false} />;
    case 'off-thread':
      return <NumberTicker value={5} suffix="+ Workers" formatLocale={false} />;
    case 'watchdog':
      return <NumberTicker value={2.5} decimals={1} prefix="~" suffix=" MB" formatLocale={false} />;
    default:
      return fallback;
  }
}

export function OptimizationCompare() {
  const [mode, setMode] = useState<'idle' | 'active'>('idle');
  const [raceRun, setRaceRun] = useState(0);
  const sectionRef = useRef<HTMLElement | null>(null);
  const isInView = useInView(sectionRef, { once: true, amount: 0.15 });
  const reduceMotion = useReducedMotion() ?? false;

  const rows = mode === 'idle' ? BENCHMARKS_IDLE : BENCHMARKS_ACTIVE;
  const specRows = mode === 'idle' ? ARCH_SPEC_ROWS_IDLE : ARCH_SPEC_ROWS_ACTIVE;
  const activeRun = Boolean(reduceMotion) || isInView || raceRun > 0;

  return (
    <section
      ref={sectionRef}
      id="optimization"
      className="scroll-mt-16 border-t border-[var(--rim-hairline)] py-20 sm:py-24"
    >
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        {/* Header */}
        <div className="mb-10 flex items-start gap-4">
          <motion.img
            src="/brand/scan.png"
            alt="ChalzDock Optimization emblem"
            width={48}
            height={48}
            whileHover={reduceMotion ? undefined : { rotate: 6, scale: 1.05 }}
            transition={SPRING_MASCOT}
            className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[var(--shadow-emblem)]"
          />
          <div>
            <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[var(--ink-muted)]">
              Optimization
            </p>
            <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[var(--ink-primary)] sm:text-4xl">
              Built like a native GPU engine.
            </h2>
          </div>
        </div>

        {/* 6-Pillar Deep Optimization Hairline Grid with SpotlightCard & NumberTicker */}
        <div className="grid grid-cols-1 border-y border-[var(--rim-hairline)] sm:grid-cols-2 lg:grid-cols-3">
          {OPTIMIZATION_PILLARS.map((pillar, idx) => {
            const isBottomRowLg = idx >= 3;
            const isRightColLg = idx % 3 === 2;
            const isRightColSm = idx % 2 === 1;
            const cellBorders = `${
              !isBottomRowLg
                ? 'border-b border-[var(--rim-hairline)]'
                : 'border-b border-[var(--rim-hairline)] lg:border-b-0'
            } ${!isRightColLg ? 'lg:border-r lg:border-[var(--rim-hairline)]' : ''} ${
              !isRightColSm ? 'sm:border-r sm:border-[var(--rim-hairline)] lg:border-r-0' : ''
            }`;

            return (
              <SpotlightCard key={pillar.id} spotSize={260} className={cellBorders}>
                <motion.div
                  initial={reduceMotion ? false : { opacity: 0, y: 12 }}
                  whileInView={{ opacity: 1, y: 0 }}
                  viewport={{ once: true, amount: 0.25 }}
                  transition={
                    reduceMotion
                      ? REDUCED_INSTANT
                      : {
                          duration: 0.42,
                          delay: PILLAR_DELAYS[idx] ?? 0.175,
                          ease: EASE_OUT_STRONG,
                        }
                  }
                  className="p-5 sm:p-6"
                >
                  <div className="flex items-baseline justify-between gap-2">
                    <span className="font-mono-tabular text-lg font-semibold tracking-[-0.02em] text-[var(--ink-primary)]">
                      {renderPillarMetric(pillar.id, pillar.metric)}
                    </span>
                    <code className="font-mono-tabular text-[10px] text-[var(--ink-subtle)]">
                      {pillar.source}
                    </code>
                  </div>
                  <h3 className="mt-2.5 text-sm font-semibold tracking-[-0.01em] text-[var(--ink-platinum)]">
                    {pillar.title}
                  </h3>
                  <p className="mt-1.5 text-xs leading-relaxed text-[var(--ink-muted)]">{pillar.detail}</p>
                </motion.div>
              </SpotlightCard>
            );
          })}
        </div>

        {/* Memory Footprint Comparison Lanes */}
        <div className="mt-12 divide-y divide-[var(--rim-hairline)]">
          <div className="pb-8 pt-2">
            <div className="mb-6 flex flex-col items-start justify-between gap-4 sm:flex-row sm:items-center">
              <div>
                <h3 className="text-sm font-semibold tracking-[-0.01em] text-[var(--ink-primary)]">
                  {rows[0]?.label}
                </h3>
                <p className="font-mono-tabular mt-0.5 text-[11px] text-[var(--ink-muted)]">
                  PrivateMemorySize64 · Lower = lighter
                </p>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <div
                  role="group"
                  aria-label="Benchmark state"
                  className="inline-flex rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] p-1 shadow-[var(--shadow-glass-btn)]"
                >
                  {(['idle', 'active'] as const).map((m) => {
                    const selected = mode === m;
                    return (
                      <button
                        key={m}
                        type="button"
                        aria-pressed={selected}
                        onClick={() => {
                          setMode(m);
                          setRaceRun((c) => c + 1);
                        }}
                        className={`relative rounded-full px-3.5 py-1.5 text-xs font-medium transition-colors duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] ${
                          selected
                            ? 'text-[var(--tab-pill-ink)]'
                            : 'text-[var(--ink-muted)] hover:text-[var(--ink-primary)]'
                        }`}
                      >
                        {selected && (
                          <motion.span
                            layoutId="benchmark-mode-pill"
                            transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                            aria-hidden="true"
                            className="absolute inset-0 rounded-full bg-[var(--tab-pill-bg)]"
                          />
                        )}
                        <span className="relative z-10">
                          {m === 'idle' ? 'Cold Idle' : 'Popups Active'}
                        </span>
                      </button>
                    );
                  })}
                </div>

                <button
                  type="button"
                  onClick={() => setRaceRun((c) => c + 1)}
                  aria-label="Replay benchmark animation"
                  title="Replay"
                  className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] text-[var(--ink-secondary)] shadow-[var(--shadow-glass-btn)] transition-[border-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-[var(--rim-hover)] hover:text-[var(--ink-primary)] motion-safe:active:scale-95"
                >
                  <RotateCcw className="h-4 w-4" />
                </button>
              </div>
            </div>

            {rows.map((row) => (
              <div key={row.label} className="space-y-4">
                {/* ChalzDock Lane */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs font-semibold text-[var(--ink-primary)]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--bar-chalz)]" />
                    ChalzDock (Rust)
                  </span>

                  <div className="relative order-3 col-span-2 mt-6 h-2.5 w-full rounded-full bg-[var(--bg-track)] sm:order-2 sm:col-span-1 sm:mt-0">
                    <motion.div
                      key={`chalz-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.chalzPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : SPRING_RACE}
                      className="h-full w-full origin-left rounded-full bg-[var(--bar-chalz)] shadow-[var(--bar-chalz-shadow)]"
                    />

                    <div
                      className="pointer-events-none absolute inset-y-0 left-0"
                      style={{ width: `${row.chalzPct}%` }}
                    >
                      <motion.div
                        key={`mascot-${raceRun}-${mode}-${row.label}`}
                        initial={reduceMotion ? false : { x: '-100%' }}
                        animate={{ x: activeRun ? '0%' : '-100%' }}
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_RACE}
                        className="relative h-full w-full"
                      >
                        <img
                          src="/brand/mascot-peek.png"
                          alt=""
                          width={28}
                          height={28}
                          style={{ filter: 'var(--shadow-mascot)' }}
                          className="absolute -top-[23px] right-0 h-[28px] w-[28px] translate-x-1/2 object-contain"
                        />
                      </motion.div>
                    </div>
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs font-semibold text-[var(--ink-primary)] sm:order-3">
                    {row.chalz}
                  </span>
                </div>

                {/* Windows 11 Built-in Shell UI Lane (Measured) */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs text-[var(--ink-badge)]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--bar-winshell-dot)]" />
                    Windows 11 Shell UI
                  </span>

                  <div className="order-3 col-span-2 h-2 w-full overflow-hidden rounded-full bg-[var(--bg-track-subtle)] sm:order-2 sm:col-span-1">
                    <motion.div
                      key={`winshell-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.winShellPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : RACE_WPF_TRANSITION}
                      className="h-full w-full origin-left rounded-full bg-[var(--bar-winshell)]"
                    />
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs text-[var(--ink-badge)] sm:order-3">
                    {row.winShell}
                  </span>
                </div>

                <p className="pt-1 font-mono-tabular text-[10px] font-medium uppercase tracking-[0.12em] text-[var(--ink-subtle)]">
                  Illustrative Architecture Baselines
                </p>

                {/* .NET / WPF Lane */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs text-[var(--ink-muted)]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--bar-wpf-dot)]" />
                    .NET / WPF Docks
                  </span>

                  <div className="order-3 col-span-2 h-2 w-full overflow-hidden rounded-full bg-[var(--bg-track-subtle)] sm:order-2 sm:col-span-1">
                    <motion.div
                      key={`wpf-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.wpfPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : RACE_WPF_TRANSITION}
                      className="h-full w-full origin-left rounded-full bg-[var(--bar-wpf)]"
                    />
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs text-[var(--ink-muted)] sm:order-3">
                    {row.wpf}
                  </span>
                </div>

                {/* Electron / JS Lane */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs text-[var(--ink-muted)]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--bar-electron-dot)]" />
                    Electron / JS Docks
                  </span>

                  <div className="order-3 col-span-2 h-2 w-full overflow-hidden rounded-full bg-[var(--bg-track-subtle)] sm:order-2 sm:col-span-1">
                    <motion.div
                      key={`electron-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.electronPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : RACE_ELECTRON_TRANSITION}
                      className="h-full w-full origin-left rounded-full bg-[var(--bar-electron)]"
                    />
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs text-[var(--ink-muted)] sm:order-3">
                    {row.electron}
                  </span>
                </div>
              </div>
            ))}
          </div>

          {/* Packaging & Runtime Spec Rows */}
          {specRows.map((spec) => {
            const SpecIcon = spec.id === 'packaging' ? Package : Gauge;
            return (
              <div key={spec.id} className="py-7 last:pb-2">
                <div className="mb-4 flex items-center justify-between gap-3">
                  <h3 className="inline-flex items-center gap-2 text-sm font-semibold tracking-[-0.01em] text-[var(--ink-primary)]">
                    <SpecIcon className="h-4 w-4 text-[var(--ink-muted)]" />
                    {spec.label}
                  </h3>
                  <span className="font-mono-tabular text-[11px] text-[var(--ink-muted)]">v1.9.4 Spec</span>
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <div className="rounded-xl border border-[var(--rim-featured)] bg-[var(--bg-spec-featured)] px-4 py-3.5 shadow-[var(--shadow-glass-btn)]">
                    <span className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-wider text-[var(--ink-secondary)]">
                      <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--bar-chalz)]" />
                      ChalzDock (Rust)
                    </span>
                    <p className="font-mono-tabular mt-1.5 text-xs font-semibold text-[var(--ink-primary)]">
                      {spec.chalz}
                    </p>
                  </div>

                  <div className="rounded-xl border border-[var(--rim-hairline)] bg-[var(--bg-surface-subtle)] px-4 py-3.5">
                    <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-[var(--ink-muted)]">
                      <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--bar-wpf-dot)]" />
                      .NET / WPF Docks
                    </span>
                    <p className="font-mono-tabular mt-1.5 text-xs text-[var(--ink-muted)]">{spec.wpf}</p>
                  </div>

                  <div className="rounded-xl border border-[var(--rim-hairline)] bg-[var(--bg-surface-subtle)] px-4 py-3.5">
                    <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-[var(--ink-muted)]">
                      <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--bar-electron-dot)]" />
                      Electron / JS Docks
                    </span>
                    <p className="font-mono-tabular mt-1.5 text-xs text-[var(--ink-muted)]">
                      {spec.electron}
                    </p>
                  </div>
                </div>
              </div>
            );
          })}
        </div>

        <p className="mt-8 border-t border-[var(--rim-hairline)] pt-5 text-xs leading-relaxed text-[var(--ink-footnote)]">
          Bars reflect measured Win11{' '}
          <span className="font-mono-tabular text-[var(--ink-badge)]">v0.1.0</span>{' '}
          <span className="font-mono-tabular text-[var(--ink-badge)]">PrivateMemorySize64</span> (
          <span className="font-mono-tabular text-[var(--ink-badge)]">35.9 MB</span> cold idle /{' '}
          <span className="font-mono-tabular text-[var(--ink-badge)]">51.6 MB</span> active) and measured
          Win11 Shell UI (<span className="font-mono-tabular text-[var(--ink-badge)]">239.7 MB</span>{' '}
          combined hosts). Current{' '}
          <span className="font-mono-tabular text-[var(--ink-badge)]">v1.9.4</span> runs{' '}
          <span className="font-mono-tabular text-[var(--ink-badge)]">~49–56 MB</span> cold idle plus{' '}
          <span className="font-mono-tabular text-[var(--ink-badge)]">~2.5 MB</span>{' '}
          <span className="font-mono-tabular text-[var(--ink-badge)]">--watchdog</span>; WPF and Electron
          bars are illustrative architecture baselines.
        </p>
      </div>
    </section>
  );
}
