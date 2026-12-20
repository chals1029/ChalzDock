import { useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { Check, Gauge, Package, RotateCcw, X } from 'lucide-react';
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

const VERIFICATION_ITEMS = [
  { label: '625/625 passing Rust tests', ok: true },
  { label: 'Build-time HLSL .cso shaders', ok: true },
  { label: '10s LazyPopup swapchain reap', ok: true },
  { label: 'Zero Electron, WebView2, or .NET', ok: false },
] as const;

// Non-uniform wave delays (shrinking gaps, capped well under 300ms)
const PILLAR_DELAYS = [0, 0.045, 0.085, 0.12, 0.15, 0.175] as const;

function renderPillarMetric(id: string, fallback: string) {
  switch (id) {
    case 'single-exe':
      return <NumberTicker value={3.75} decimals={2} suffix=" MiB" formatLocale={false} />;
    case 'adaptive-pacing':
      return <NumberTicker value={150} suffix="ms ↔ VSync" formatLocale={false} />;
    case 'lazy-reap':
      return <NumberTicker value={10} suffix="s Reap" formatLocale={false} />;
    case 'off-thread':
      return <NumberTicker value={5} suffix=" Workers" formatLocale={false} />;
    case 'watchdog-tests':
      return <NumberTicker value={625} suffix=" / 625" formatLocale={false} />;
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
      className="scroll-mt-16 border-t border-white/[0.08] py-20 sm:py-24"
    >
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        {/* Header */}
        <div className="mb-12 flex flex-col items-start justify-between gap-6 lg:flex-row lg:items-end">
          <div className="flex items-start gap-4">
            <motion.img
              src="/brand/scan.png"
              alt="ChalzDock Optimization emblem"
              width={48}
              height={48}
              whileHover={reduceMotion ? undefined : { rotate: 6, scale: 1.05 }}
              transition={SPRING_MASCOT}
              className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[0_12px_30px_rgba(0,0,0,0.62)]"
            />
            <div>
              <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[#9EA3B0]">
                Systems Engineering &amp; Benchmarks
              </p>
              <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[#F4F4F5] sm:text-4xl">
                Built like a native Windows GPU engine.
              </h2>
              <p className="mt-2 max-w-2xl text-sm leading-relaxed text-[#9EA3B0]">
                Every frame, swapchain, and worker thread is engineered to leave your CPU and GPU untouched during real work and fullscreen games.
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div
              role="group"
              aria-label="Benchmark state"
              className="inline-flex rounded-full border border-white/[0.1] bg-[#0E1015] p-1"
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
                      selected ? 'text-[#08090B]' : 'text-[#9EA3B0] hover:text-[#F4F4F5]'
                    }`}
                  >
                    {selected && (
                      <motion.span
                        layoutId="benchmark-mode-pill"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                        aria-hidden="true"
                        className="absolute inset-0 rounded-full bg-[#E4E4E7]"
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
              className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full border border-white/[0.1] bg-[#0E1015] text-[#D4D4D8] transition-[border-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:text-white motion-safe:active:scale-95"
            >
              <RotateCcw className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* 6-Pillar Deep Optimization Hairline Grid with SpotlightCard & NumberTicker */}
        <div className="grid grid-cols-1 border-y border-white/[0.08] sm:grid-cols-2 lg:grid-cols-3">
          {OPTIMIZATION_PILLARS.map((pillar, idx) => {
            const isBottomRowLg = idx >= 3;
            const isRightColLg = idx % 3 === 2;
            const isRightColSm = idx % 2 === 1;
            const cellBorders = `${
              !isBottomRowLg
                ? 'border-b border-white/[0.08]'
                : 'border-b border-white/[0.08] lg:border-b-0'
            } ${!isRightColLg ? 'lg:border-r lg:border-white/[0.08]' : ''} ${
              !isRightColSm ? 'sm:border-r sm:border-white/[0.08] lg:border-r-0' : ''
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
                    <span className="font-mono-tabular text-lg font-semibold tracking-[-0.02em] text-[#F4F4F5]">
                      {renderPillarMetric(pillar.id, pillar.metric)}
                    </span>
                    <code className="font-mono-tabular text-[10px] text-[#7D8494]">
                      {pillar.source}
                    </code>
                  </div>
                  <h3 className="mt-2.5 text-sm font-semibold tracking-[-0.01em] text-[#E4E4E7]">
                    {pillar.title}
                  </h3>
                  <p className="mt-1.5 text-xs leading-relaxed text-[#9EA3B0]">{pillar.detail}</p>
                </motion.div>
              </SpotlightCard>
            );
          })}
        </div>

        {/* Memory Footprint Comparison Lanes */}
        <div className="mt-12 divide-y divide-white/[0.08]">
          {rows.map((row) => (
            <div key={row.label} className="pb-8 pt-2">
              <div className="mb-5 flex flex-wrap items-baseline justify-between gap-3">
                <h3 className="text-sm font-semibold tracking-[-0.01em] text-[#F4F4F5]">
                  {row.label}
                </h3>
                <span className="font-mono-tabular text-[11px] text-[#9EA3B0]">
                  PrivateMemorySize64 · Lower = lighter
                </span>
              </div>

              <div className="space-y-4">
                {/* ChalzDock Lane */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs font-semibold text-[#F4F4F5]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-[#E4E4E7]" />
                    ChalzDock (Rust)
                  </span>

                  <div className="relative order-3 col-span-2 mt-6 h-2.5 w-full rounded-full bg-white/[0.05] sm:order-2 sm:col-span-1 sm:mt-0">
                    <motion.div
                      key={`chalz-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.chalzPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : SPRING_RACE}
                      className="h-full w-full origin-left rounded-full bg-[#E4E4E7] shadow-[0_0_16px_rgba(228,228,231,0.28)]"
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
                          className="absolute -top-[23px] right-0 h-[28px] w-[28px] translate-x-1/2 object-contain drop-shadow-[0_6px_12px_rgba(0,0,0,0.8)]"
                        />
                      </motion.div>
                    </div>
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs font-semibold text-[#F4F4F5] sm:order-3">
                    {row.chalz}
                  </span>
                </div>

                {/* Windows 11 Built-in Shell UI Lane (Measured) */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs text-[#C4C7D0]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-[#A1A5B2]" />
                    Windows 11 Shell UI
                  </span>

                  <div className="order-3 col-span-2 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:order-2 sm:col-span-1">
                    <motion.div
                      key={`winshell-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.winShellPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : RACE_WPF_TRANSITION}
                      className="h-full w-full origin-left rounded-full bg-[#A1A5B2]/65"
                    />
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs text-[#C4C7D0] sm:order-3">
                    {row.winShell}
                  </span>
                </div>

                <p className="pt-1 font-mono-tabular text-[10px] font-medium uppercase tracking-[0.12em] text-[#7D8494]">
                  Illustrative Architecture Baselines
                </p>

                {/* .NET / WPF Lane */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs text-[#9EA3B0]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-500" />
                    .NET / WPF Docks
                  </span>

                  <div className="order-3 col-span-2 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:order-2 sm:col-span-1">
                    <motion.div
                      key={`wpf-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.wpfPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : RACE_WPF_TRANSITION}
                      className="h-full w-full origin-left rounded-full bg-zinc-500/75"
                    />
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs text-[#9EA3B0] sm:order-3">
                    {row.wpf}
                  </span>
                </div>

                {/* Electron / JS Lane */}
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-2 sm:grid-cols-[175px_1fr_210px]">
                  <span className="flex items-center gap-2 text-xs text-[#9EA3B0]">
                    <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-600" />
                    Electron / JS Docks
                  </span>

                  <div className="order-3 col-span-2 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:order-2 sm:col-span-1">
                    <motion.div
                      key={`electron-${raceRun}-${mode}-${row.label}`}
                      style={{ originX: 0 }}
                      initial={reduceMotion ? false : { scaleX: 0 }}
                      animate={{ scaleX: activeRun ? row.electronPct / 100 : 0 }}
                      transition={reduceMotion ? REDUCED_INSTANT : RACE_ELECTRON_TRANSITION}
                      className="h-full w-full origin-left rounded-full bg-zinc-700"
                    />
                  </div>

                  <span className="font-mono-tabular order-2 text-right text-xs text-[#9EA3B0] sm:order-3">
                    {row.electron}
                  </span>
                </div>
              </div>
            </div>
          ))}

          {/* Packaging & Runtime Spec Rows */}
          {specRows.map((spec) => {
            const SpecIcon = spec.id === 'packaging' ? Package : Gauge;
            return (
              <div key={spec.id} className="py-7 last:pb-2">
                <div className="mb-4 flex items-center justify-between gap-3">
                  <h3 className="inline-flex items-center gap-2 text-sm font-semibold tracking-[-0.01em] text-[#F4F4F5]">
                    <SpecIcon className="h-4 w-4 text-[#9EA3B0]" />
                    {spec.label}
                  </h3>
                  <span className="font-mono-tabular text-[11px] text-[#9EA3B0]">v1.7.0 Spec</span>
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <div className="rounded-xl border border-white/[0.14] bg-[#12151C] px-4 py-3.5">
                    <span className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-wider text-[#D4D4D8]">
                      <span className="h-2 w-2 shrink-0 rounded-full bg-[#E4E4E7]" />
                      ChalzDock (Rust)
                    </span>
                    <p className="font-mono-tabular mt-1.5 text-xs font-semibold text-[#F4F4F5]">
                      {spec.chalz}
                    </p>
                  </div>

                  <div className="rounded-xl border border-white/[0.08] bg-[#0C0E13] px-4 py-3.5">
                    <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-[#9EA3B0]">
                      <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-500" />
                      .NET / WPF Docks
                    </span>
                    <p className="font-mono-tabular mt-1.5 text-xs text-[#9EA3B0]">{spec.wpf}</p>
                  </div>

                  <div className="rounded-xl border border-white/[0.08] bg-[#0C0E13] px-4 py-3.5">
                    <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-[#9EA3B0]">
                      <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-600" />
                      Electron / JS Docks
                    </span>
                    <p className="font-mono-tabular mt-1.5 text-xs text-[#9EA3B0]">
                      {spec.electron}
                    </p>
                  </div>
                </div>
              </div>
            );
          })}
        </div>

        {/* Inline Verification Strip */}
        <div className="mt-8 grid grid-cols-1 gap-x-6 gap-y-3 border-t border-white/[0.08] pt-6 text-xs sm:grid-cols-2 lg:grid-cols-4">
          {VERIFICATION_ITEMS.map((item) => (
            <div key={item.label} className="flex items-center gap-2 text-[#D4D4D8]">
              {item.ok ? (
                <Check className="h-4 w-4 shrink-0 text-[#E4E4E7]" />
              ) : (
                <X className="h-4 w-4 shrink-0 text-[#7D8494]" />
              )}
              <span className="font-medium leading-snug">{item.label}</span>
            </div>
          ))}
        </div>

        <p className="mt-5 text-xs leading-relaxed text-[#8A909E]">
          Memory bars reflect measured Win11{' '}
          <span className="font-mono-tabular text-[#C4C7D0]">v0.1.0</span>{' '}
          <span className="font-mono-tabular text-[#C4C7D0]">PrivateMemorySize64</span> samples (
          <span className="font-mono-tabular text-[#C4C7D0]">35.9 MB</span> cold idle /{' '}
          <span className="font-mono-tabular text-[#C4C7D0]">51.6 MB</span> active popups); current{' '}
          <span className="font-mono-tabular text-[#C4C7D0]">v1.7.0</span> with native D3D11 HLSL
          Liquid Glass runs <span className="font-mono-tabular text-[#C4C7D0]">~52–64 MB</span> cold
          idle and <span className="font-mono-tabular text-[#C4C7D0]">~2.3 MB</span>{' '}
          <span className="font-mono-tabular text-[#C4C7D0]">--watchdog</span>. Windows 11 Shell UI
          combines measured{' '}
          <span className="font-mono-tabular text-[#C4C7D0]">StartMenuExperienceHost</span> (139.1
          MB) + <span className="font-mono-tabular text-[#C4C7D0]">SearchHost</span> (52.4 MB) +{' '}
          <span className="font-mono-tabular text-[#C4C7D0]">ShellExperienceHost</span> (48.2 MB)
          private memory (<span className="font-mono-tabular text-[#C4C7D0]">explorer.exe</span>{' '}
          runs underneath). WPF and Electron figures represent typical illustrative architecture
          tiers rather than third-party benchmark runs.
        </p>
      </div>
    </section>
  );
}
