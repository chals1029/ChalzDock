import { useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { RotateCcw } from 'lucide-react';
import {
  ARCH_SPEC_ROWS_ACTIVE,
  ARCH_SPEC_ROWS_IDLE,
  BENCHMARKS_ACTIVE,
  BENCHMARKS_IDLE,
  OPTIMIZATION_PILLARS,
} from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT, SPRING_SLIDE, waveDelay } from '../lib/motionTokens';
import { NumberTicker, Reveal, SectionHeader, SpotlightCard } from './MotionPrimitives';

type Mode = 'idle' | 'active';

const SPEC_COLUMNS = [
  { key: 'chalz', label: 'ChalzDock' },
  { key: 'wpf', label: '.NET / WPF' },
  { key: 'electron', label: 'Electron' },
] as const;

interface LaneProps {
  name: string;
  value: string;
  pct: number;
  color: string;
  /** Heavier runtimes take longer to arrive, so the bar's speed tells the same story as its length. */
  duration: number;
  lead?: boolean;
  run: boolean;
  reduceMotion: boolean;
}

function Lane({ name, value, pct, color, duration, lead = false, run, reduceMotion }: LaneProps) {
  const transition = reduceMotion ? REDUCED_INSTANT : { duration, ease: EASE_OUT_STRONG };
  return (
    <div>
      <div className="flex items-baseline justify-between gap-4 text-[13px]">
        <span className={lead ? 'font-semibold text-[var(--ink-primary)]' : 'text-[var(--ink-secondary)]'}>
          {name}
        </span>
        <span
          className={`text-right tabular-nums ${
            lead ? 'font-semibold text-[var(--ink-primary)]' : 'text-[var(--ink-muted)]'
          }`}
        >
          {value}
        </span>
      </div>
      <div
        className={`relative h-3 w-full rounded-full bg-[var(--bg-track)] ${lead ? 'mt-8' : 'mt-2'}`}
      >
        <div className="absolute inset-0 overflow-hidden rounded-full">
          {/* Slides in from the left at full size, so the rounded cap is never squashed. */}
          <motion.div
            style={{ width: `${pct}%`, backgroundColor: color }}
            initial={{ transform: reduceMotion ? 'translateX(0%)' : 'translateX(-101%)' }}
            animate={{ transform: run ? 'translateX(0%)' : 'translateX(-101%)' }}
            transition={transition}
            className="h-full rounded-full"
          />
        </div>
        {lead && (
          <div className="pointer-events-none absolute inset-y-0 left-0" style={{ width: `${pct}%` }}>
            <motion.div
              initial={{ transform: reduceMotion ? 'translateX(0%)' : 'translateX(-100%)' }}
              animate={{ transform: run ? 'translateX(0%)' : 'translateX(-100%)' }}
              transition={transition}
              className="relative h-full w-full"
            >
              <img
                src="/brand/mascot-peek.png"
                alt=""
                width={34}
                height={34}
                style={{ filter: 'var(--shadow-mascot)' }}
                className="absolute -top-[28px] right-0 h-[34px] w-[34px] translate-x-1/2 object-contain"
              />
            </motion.div>
          </div>
        )}
      </div>
    </div>
  );
}

export function OptimizationCompare() {
  const [mode, setMode] = useState<Mode>('idle');
  const [raceRun, setRaceRun] = useState(0);
  const raceRef = useRef<HTMLDivElement | null>(null);
  const inView = useInView(raceRef, { once: true, amount: 0.35 });
  const reduceMotion = useReducedMotion() ?? false;

  const row = (mode === 'idle' ? BENCHMARKS_IDLE : BENCHMARKS_ACTIVE)[0];
  const specRows = mode === 'idle' ? ARCH_SPEC_ROWS_IDLE : ARCH_SPEC_ROWS_ACTIVE;
  const laneProps = { run: reduceMotion || inView, reduceMotion };

  return (
    <section
      id="optimization"
      className="scroll-mt-12 border-t border-[var(--rim-hairline)] py-20 sm:py-28"
    >
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <SectionHeader emblem="/brand/scan.png" title="Built like a native GPU engine." />

        <div ref={raceRef} className="grid gap-10 lg:grid-cols-[300px_minmax(0,1fr)] lg:gap-16">
          <Reveal>
            <p>
              <NumberTicker
                value={mode === 'idle' ? 35.9 : 51.6}
                decimals={1}
                className="text-[4.25rem] font-semibold leading-none tracking-[-0.07em] text-[var(--ink-primary)] sm:text-[5rem]"
              />
              <span className="ml-2 text-xl font-medium text-[var(--ink-muted)]">MB</span>
            </p>
            <p className="mt-3 max-w-[34ch] text-[15px] leading-relaxed text-[var(--ink-muted)]">
              Private memory{' '}
              {mode === 'idle' ? 'after a five-second cold idle' : 'with popups open'}, measured on
              Windows 11 with v0.1.0. Lower is lighter.
            </p>

            <div className="mt-6 flex items-center gap-2">
              <div
                role="group"
                aria-label="Benchmark state"
                className="inline-flex rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] p-1"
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
                      className={`press relative rounded-full px-3.5 py-2 text-[13px] font-medium ${
                        selected
                          ? 'text-[var(--tab-pill-ink)]'
                          : 'text-[var(--ink-muted)] hover:text-[var(--ink-primary)]'
                      }`}
                    >
                      {selected && (
                        <motion.span
                          layoutId="benchmark-mode-pill"
                          transition={reduceMotion ? REDUCED_INSTANT : SPRING_SLIDE}
                          aria-hidden="true"
                          className="absolute inset-0 rounded-full bg-[var(--tab-pill-bg)]"
                        />
                      )}
                      <span className="relative z-10">{m === 'idle' ? 'Cold idle' : 'Popups open'}</span>
                    </button>
                  );
                })}
              </div>
              <button
                type="button"
                onClick={() => setRaceRun((c) => c + 1)}
                aria-label="Replay benchmark animation"
                title="Replay"
                className="press inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] text-[var(--ink-secondary)] hover:border-[var(--rim-hover)] hover:text-[var(--ink-primary)]"
              >
                <RotateCcw className="h-4 w-4" aria-hidden="true" />
              </button>
            </div>
          </Reveal>

          <div key={`${mode}-${raceRun}`} className="space-y-6">
            <Lane {...laneProps} lead name="ChalzDock" value={row.chalz} pct={row.chalzPct} color="var(--bar-chalz)" duration={0.55} />
            <Lane {...laneProps} name="Windows 11 shell UI" value={row.winShell} pct={row.winShellPct} color="var(--bar-winshell)" duration={0.95} />
            <Lane {...laneProps} name=".NET / WPF docks, illustrative" value={row.wpf} pct={row.wpfPct} color="var(--bar-wpf)" duration={0.8} />
            <Lane {...laneProps} name="Electron docks, illustrative" value={row.electron} pct={row.electronPct} color="var(--bar-electron)" duration={1.15} />
          </div>
        </div>

        <p className="mt-10 max-w-3xl text-[13px] leading-relaxed text-[var(--ink-footnote)]">
          The current v1.9.10 idles at ~49–56 MB plus a ~2.5 MB watchdog. The Windows 11 shell figure
          is its measured hosts combined. WPF and Electron figures are typical baselines, not
          measured products.
        </p>

        <Reveal className="mt-14 text-[13px]">
          <div
            aria-hidden="true"
            className="hidden grid-cols-[1.1fr_1.5fr_1.3fr_1.3fr] gap-6 border-b border-[var(--rim-subtle)] py-3 text-[var(--ink-muted)] sm:grid"
          >
            <span />
            {SPEC_COLUMNS.map((col) => (
              <span key={col.key}>{col.label}</span>
            ))}
          </div>
          {specRows.map((spec) => (
            <div
              key={spec.label}
              className="grid gap-x-6 gap-y-2.5 border-b border-[var(--rim-hairline)] py-5 sm:grid-cols-[1.1fr_1.5fr_1.3fr_1.3fr] sm:py-4"
            >
              <h3 className="font-semibold text-[var(--ink-secondary)] sm:font-medium">{spec.label}</h3>
              {SPEC_COLUMNS.map((col) => (
                <p
                  key={col.key}
                  className={`grid grid-cols-[104px_1fr] gap-3 sm:block ${
                    col.key === 'chalz'
                      ? 'font-medium text-[var(--ink-primary)]'
                      : 'text-[var(--ink-muted)]'
                  }`}
                >
                  <span className="font-normal text-[var(--ink-muted)] sm:sr-only">{col.label}</span>
                  <span>{spec[col.key]}</span>
                </p>
              ))}
            </div>
          ))}
        </Reveal>

        <div className="mt-14 grid grid-cols-1 gap-px overflow-hidden rounded-[22px] border border-[var(--rim-hairline)] bg-[var(--rim-hairline)] sm:grid-cols-2 lg:grid-cols-3">
          {OPTIMIZATION_PILLARS.map((pillar, idx) => (
            <SpotlightCard key={pillar.id} className="bg-[var(--bg-card-idle)]">
              <Reveal delay={waveDelay(idx)} className="p-6 sm:p-7">
                <p className="text-[1.45rem] font-semibold tabular-nums tracking-[-0.03em] text-[var(--ink-primary)]">
                  {pillar.metric}
                </p>
                <h3 className="mt-3 text-[15px] font-semibold tracking-[-0.01em] text-[var(--ink-platinum)]">
                  {pillar.title}
                </h3>
                <p className="mt-1.5 text-[13px] leading-relaxed text-[var(--ink-muted)]">{pillar.detail}</p>
              </Reveal>
            </SpotlightCard>
          ))}
        </div>
      </div>
    </section>
  );
}
