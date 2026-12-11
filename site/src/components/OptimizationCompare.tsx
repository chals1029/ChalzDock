import { useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { Check, Cpu, Gauge, Layers, Package, RotateCcw, ShieldCheck, X, Zap } from 'lucide-react';
import {
  ARCH_SPEC_ROWS_ACTIVE,
  ARCH_SPEC_ROWS_IDLE,
  BENCHMARKS_ACTIVE,
  BENCHMARKS_IDLE,
  LINUX_FOOTPRINT_ROWS,
  LINUX_SPEC_ROWS,
  type PlatformId,
} from '../data/dockData';
import {
  RACE_ELECTRON_TRANSITION,
  RACE_WPF_TRANSITION,
  REDUCED_INSTANT,
  SPRING_MASCOT,
  SPRING_NODE,
  SPRING_RACE,
} from '../lib/motionTokens';

const WINDOWS_VERIFICATION_ITEMS = [
  { icon: Cpu, label: '373/373 unit tests passing', ok: true },
  { icon: Layers, label: '10s LazyPopup Swapchain Reap', ok: true },
  { icon: Zap, label: 'Zero Chromium or WebView2', ok: true },
  { icon: X, label: 'Telemetry or Cloud Bloat', ok: false },
] as const;

const LINUX_VERIFICATION_ITEMS = [
  { icon: ShieldCheck, label: 'Ubuntu 24.04 CI green', ok: true },
  { icon: Cpu, label: '22/22 core unit tests', ok: true },
  { icon: Layers, label: '0 clippy warnings (-D warnings)', ok: true },
  { icon: X, label: 'Chromium or Node.js processes', ok: false },
] as const;

interface OptimizationCompareProps {
  platform: PlatformId;
  onPlatformChange: (platform: PlatformId) => void;
}

export function OptimizationCompare({ platform, onPlatformChange }: OptimizationCompareProps) {
  const [mode, setMode] = useState<'idle' | 'active'>('idle');
  const [raceRun, setRaceRun] = useState(0);
  const sectionRef = useRef<HTMLElement | null>(null);
  const isInView = useInView(sectionRef, { once: true, amount: 0.15 });
  const reduceMotion = useReducedMotion() ?? false;

  const isWindows = platform === 'windows';
  const rows = mode === 'idle' ? BENCHMARKS_IDLE : BENCHMARKS_ACTIVE;
  const specRows = mode === 'idle' ? ARCH_SPEC_ROWS_IDLE : ARCH_SPEC_ROWS_ACTIVE;
  const activeRun = Boolean(reduceMotion) || isInView || raceRun > 0;

  return (
    <section
      ref={sectionRef}
      id="performance"
      className="border-t border-white/[0.07] py-20 sm:py-24"
    >
      <div className="mx-auto max-w-5xl px-4">
        {/* Header */}
        <div className="mb-12 flex flex-col items-start justify-between gap-5 lg:flex-row lg:items-end">
          <div className="flex items-center gap-4">
            <motion.img
              src="/brand/scan.png"
              alt="ChalzDock Scan Mascot"
              width={48}
              height={48}
              whileHover={reduceMotion ? undefined : { rotate: 6, scale: 1.05 }}
              transition={SPRING_MASCOT}
              className="h-12 w-12 shrink-0 rounded-[13px] shadow-[0_10px_28px_rgba(0,0,0,0.6)]"
            />
            <div>
              <h2 className="text-2xl font-bold tracking-[-0.03em] text-zinc-100 sm:text-4xl">
                {isWindows
                  ? 'Native Rust speed. Light private RAM.'
                  : '32.5 MiB PSS live Wayland RAM. 380 KB tarball.'}
              </h2>
              <p className="mt-1.5 text-sm text-zinc-400">
                {isWindows
                  ? 'Local Win11 sample (PrivateMemorySize64) vs Windows 11 Shell UI & architecture tiers.'
                  : 'Verified Ubuntu 24.04 CI artifact vs illustrative Linux desktop shell bundles.'}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {/* Windows | Linux Platform Toggle */}
            <div
              role="group"
              aria-label="Benchmark platform"
              className="inline-flex max-w-full flex-wrap rounded-full border border-white/10 bg-[#101216] p-1"
            >
              {(['windows', 'linux'] as const).map((p) => {
                const active = platform === p;
                return (
                  <button
                    key={p}
                    type="button"
                    aria-pressed={active}
                    onClick={() => {
                      onPlatformChange(p);
                      setRaceRun((c) => c + 1);
                    }}
                    className={`relative rounded-full px-3.5 py-1.5 text-xs font-medium transition-colors duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] ${
                      active ? 'text-[#08090B]' : 'text-zinc-400 hover:text-zinc-100'
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="bench-platform-pill"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                        aria-hidden="true"
                        className="absolute inset-0 rounded-full bg-[#E4E4E7]"
                      />
                    )}
                    <span className="relative z-10">{p === 'windows' ? 'Windows' : 'Linux'}</span>
                  </button>
                );
              })}
            </div>

            {isWindows && (
              <div
                role="group"
                aria-label="Benchmark state"
                className="inline-flex rounded-full border border-white/10 bg-[#101216] p-1"
              >
                {(['idle', 'active'] as const).map((m) => (
                  <button
                    key={m}
                    type="button"
                    aria-pressed={mode === m}
                    onClick={() => {
                      setMode(m);
                      setRaceRun((c) => c + 1);
                    }}
                    className={`rounded-full px-3.5 py-1.5 text-xs font-medium transition-[background-color,color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] ${
                      mode === m
                        ? 'bg-[#E4E4E7] text-[#08090B]'
                        : 'text-zinc-400 hover:text-zinc-100'
                    }`}
                  >
                    {m === 'idle' ? 'Cold Idle' : 'Popups Active'}
                  </button>
                ))}
              </div>
            )}

            <button
              type="button"
              onClick={() => setRaceRun((c) => c + 1)}
              aria-label="Replay race"
              title="Replay race"
              className="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-full border border-white/10 bg-[#101216] text-zinc-300 transition-[border-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/20 hover:text-white motion-safe:active:scale-95"
            >
              <RotateCcw className="h-4 w-4" />
            </button>
          </div>
        </div>

        {isWindows ? (
          <>
            {/* Windows GPU scaleX Race Lanes */}
            <div className="divide-y divide-white/[0.07]">
              {rows.map((row) => (
                <div key={row.label} className="py-7 first:pt-2 last:pb-2">
                  <div className="mb-4 flex items-baseline justify-between gap-3">
                    <h3 className="text-sm font-semibold tracking-[-0.01em] text-zinc-100">
                      {row.label}
                    </h3>
                    <span className="font-mono-tabular text-[11px] text-zinc-400">
                      Lower = lighter
                    </span>
                  </div>

                  <div className="space-y-4">
                    {/* ChalzDock Lane */}
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 sm:grid-cols-[165px_1fr_210px]">
                      <span className="flex items-center gap-2 text-xs font-semibold text-zinc-100">
                        <span className="h-2 w-2 shrink-0 rounded-full bg-[#E4E4E7]" />
                        ChalzDock (Rust)
                      </span>

                      <div className="col-span-2 order-3 relative mt-6 h-2.5 w-full rounded-full bg-white/[0.05] sm:col-span-1 sm:order-2 sm:mt-0">
                        <motion.div
                          key={`chalz-${raceRun}-${mode}-${row.label}`}
                          style={{ originX: 0 }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? row.chalzPct / 100 : 0 }}
                          transition={reduceMotion ? REDUCED_INSTANT : SPRING_RACE}
                          className="h-full w-full rounded-full bg-[#E4E4E7] shadow-[0_0_16px_rgba(228,228,231,0.28)]"
                        />

                        {/* Mascot riding atop the platinum bar endcap via GPU translateX */}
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

                      <span className="font-mono-tabular order-2 text-right text-xs font-semibold text-zinc-100 sm:order-3">
                        {row.chalz}
                      </span>
                    </div>

                    {/* Windows 11 Built-in Shell UI Lane (Measured) */}
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 sm:grid-cols-[165px_1fr_210px]">
                      <span className="flex items-center gap-2 text-xs text-sky-300/90">
                        <span className="h-2 w-2 shrink-0 rounded-full bg-sky-400/80" />
                        Windows 11 Shell UI
                      </span>

                      <div className="col-span-2 order-3 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:col-span-1 sm:order-2">
                        <motion.div
                          key={`winshell-${raceRun}-${mode}-${row.label}`}
                          style={{ originX: 0 }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? row.winShellPct / 100 : 0 }}
                          transition={reduceMotion ? REDUCED_INSTANT : RACE_WPF_TRANSITION}
                          className="h-full w-full rounded-full bg-sky-400/55"
                        />
                      </div>

                      <span className="font-mono-tabular order-2 text-right text-xs text-sky-300/90 sm:order-3">
                        {row.winShell}
                      </span>
                    </div>

                    {/* Architecture Baselines (Illustrative) */}
                    <p className="pt-1 text-[11px] font-medium uppercase tracking-wider text-zinc-400">
                      Architecture Baselines (Illustrative)
                    </p>

                    {/* .NET / WPF Lane */}
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 sm:grid-cols-[165px_1fr_210px]">
                      <span className="flex items-center gap-2 text-xs text-zinc-400">
                        <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-500" />
                        .NET / WPF Docks
                      </span>

                      <div className="col-span-2 order-3 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:col-span-1 sm:order-2">
                        <motion.div
                          key={`wpf-${raceRun}-${mode}-${row.label}`}
                          style={{ originX: 0 }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? row.wpfPct / 100 : 0 }}
                          transition={reduceMotion ? REDUCED_INSTANT : RACE_WPF_TRANSITION}
                          className="h-full w-full rounded-full bg-zinc-500/80"
                        />
                      </div>

                      <span className="font-mono-tabular order-2 text-right text-xs text-zinc-400 sm:order-3">
                        {row.wpf}
                      </span>
                    </div>

                    {/* Electron / JS Lane */}
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 sm:grid-cols-[165px_1fr_210px]">
                      <span className="flex items-center gap-2 text-xs text-zinc-400">
                        <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-600" />
                        Electron / JS Docks
                      </span>

                      <div className="col-span-2 order-3 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:col-span-1 sm:order-2">
                        <motion.div
                          key={`electron-${raceRun}-${mode}-${row.label}`}
                          style={{ originX: 0 }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? row.electronPct / 100 : 0 }}
                          transition={reduceMotion ? REDUCED_INSTANT : RACE_ELECTRON_TRANSITION}
                          className="h-full w-full rounded-full bg-zinc-700"
                        />
                      </div>

                      <span className="font-mono-tabular order-2 text-right text-xs text-zinc-400 sm:order-3">
                        {row.electron}
                      </span>
                    </div>
                  </div>
                </div>
              ))}

              {/* Qualitative Architecture Spec Rows */}
              {specRows.map((spec) => {
                const SpecIcon = spec.id === 'packaging' ? Package : Gauge;
                return (
                  <div key={spec.id} className="py-7 last:pb-2">
                    <div className="mb-4 flex items-center justify-between gap-3">
                      <h3 className="inline-flex items-center gap-2 text-sm font-semibold tracking-[-0.01em] text-zinc-100">
                        <SpecIcon className="h-4 w-4 text-zinc-400" />
                        {spec.label}
                      </h3>
                      <span className="font-mono-tabular text-[11px] text-zinc-400">
                        v1.3.0 Spec
                      </span>
                    </div>

                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                      <div className="rounded-xl border border-white/15 bg-[#12151C] px-3.5 py-3">
                        <span className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-wider text-zinc-300">
                          <span className="h-2 w-2 shrink-0 rounded-full bg-[#E4E4E7]" />
                          ChalzDock (Rust)
                        </span>
                        <p className="font-mono-tabular mt-1.5 text-xs font-semibold text-zinc-100">
                          {spec.chalz}
                        </p>
                      </div>

                      <div className="rounded-xl border border-white/10 bg-[#0D0F13] px-3.5 py-3">
                        <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-zinc-400">
                          <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-500" />
                          .NET / WPF Docks
                        </span>
                        <p className="font-mono-tabular mt-1.5 text-xs text-zinc-400">
                          {spec.wpf}
                        </p>
                      </div>

                      <div className="rounded-xl border border-white/10 bg-[#0D0F13] px-3.5 py-3">
                        <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-zinc-400">
                          <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-600" />
                          Electron / JS Docks
                        </span>
                        <p className="font-mono-tabular mt-1.5 text-xs text-zinc-400">
                          {spec.electron}
                        </p>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>

            {/* Compact 4-item inline verification strip */}
            <div className="mt-8 grid grid-cols-1 gap-x-6 gap-y-3 border-t border-white/[0.07] pt-6 text-xs sm:grid-cols-2 lg:grid-cols-4">
              {WINDOWS_VERIFICATION_ITEMS.map((item) => (
                <div key={item.label} className="flex items-center gap-2 text-zinc-300">
                  {item.ok ? (
                    <Check className="h-4 w-4 shrink-0 text-[#E4E4E7]" />
                  ) : (
                    <X className="h-4 w-4 shrink-0 text-zinc-400" />
                  )}
                  <span className="font-medium leading-snug text-zinc-300">{item.label}</span>
                </div>
              ))}
            </div>

            <p className="mt-5 text-xs leading-relaxed text-zinc-400">
              Bar values show measured Win11 <span className="font-mono-tabular text-zinc-300">v0.1.0</span>{' '}
              samples (<span className="font-mono-tabular text-zinc-300">35.9 MB</span> cold idle /{' '}
              <span className="font-mono-tabular text-zinc-300">51.6 MB</span> active popups); current{' '}
              <span className="font-mono-tabular text-zinc-300">v1.3.0</span> with native D3D11 HLSL
              Liquid Glass runs <span className="font-mono-tabular text-zinc-300">~64 MB</span> cold
              idle and <span className="font-mono-tabular text-zinc-300">~2.1 MB</span>{' '}
              <span className="font-mono-tabular text-zinc-300">--watchdog</span>. Windows 11 Shell
              UI combines measured{' '}
              <span className="font-mono-tabular text-zinc-300">StartMenuExperienceHost</span> (139.1 MB)
              + <span className="font-mono-tabular text-zinc-300">SearchHost</span> (52.4 MB) +{' '}
              <span className="font-mono-tabular text-zinc-300">ShellExperienceHost</span> (48.2 MB)
              private memory (<span className="font-mono-tabular text-zinc-300">explorer.exe</span>{' '}
              runs underneath). WPF and Electron bars are illustrative tiers.
            </p>
          </>
        ) : (
          <>
            {/* Linux Verified Package Footprint Lanes */}
            <div className="divide-y divide-white/[0.07]">
              {LINUX_FOOTPRINT_ROWS.map((row) => (
                <div key={row.label} className="py-7 first:pt-2 last:pb-2">
                  <div className="mb-4 flex items-baseline justify-between gap-3">
                    <h3 className="text-sm font-semibold tracking-[-0.01em] text-zinc-100">
                      {row.label}
                    </h3>
                    <span className="font-mono-tabular text-[11px] text-zinc-400">
                      Lower = lighter
                    </span>
                  </div>

                  <div className="space-y-4">
                    {/* ChalzDockLinux Lane */}
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 sm:grid-cols-[195px_1fr_210px]">
                      <span className="flex items-center gap-2 text-xs font-semibold text-zinc-100">
                        <span className="h-2 w-2 shrink-0 rounded-full bg-[#E4E4E7]" />
                        ChalzDockLinux (Rust)
                      </span>

                      <div className="col-span-2 order-3 relative mt-6 h-2.5 w-full rounded-full bg-white/[0.05] sm:col-span-1 sm:order-2 sm:mt-0">
                        <div
                          className="h-full min-w-[6px]"
                          style={{ width: `${row.chalzPct}%` }}
                        >
                          <motion.div
                            key={`linux-chalz-${raceRun}`}
                            style={{ originX: 0 }}
                            initial={reduceMotion ? false : { scaleX: 0 }}
                            animate={{ scaleX: activeRun ? 1 : 0 }}
                            transition={reduceMotion ? REDUCED_INSTANT : SPRING_RACE}
                            className="h-full w-full rounded-full bg-[#E4E4E7] shadow-[0_0_16px_rgba(228,228,231,0.28)]"
                          />
                        </div>

                        <div
                          className="pointer-events-none absolute inset-y-0 left-0 min-w-[6px]"
                          style={{ width: `${row.chalzPct}%` }}
                        >
                          <motion.div
                            key={`linux-mascot-${raceRun}`}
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

                      <span className="font-mono-tabular order-2 text-right text-xs font-semibold text-zinc-100 sm:order-3">
                        {row.chalz}
                      </span>
                    </div>

                    <p className="pt-1 text-[11px] font-medium uppercase tracking-wider text-zinc-400">
                      Architecture Baselines (Illustrative)
                    </p>

                    {/* Native Shell Bundle (Illustrative) */}
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 sm:grid-cols-[195px_1fr_210px]">
                      <span className="flex items-center gap-2 text-xs text-zinc-400">
                        <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-500" />
                        Native Desktop Shell Bundle
                      </span>

                      <div className="col-span-2 order-3 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:col-span-1 sm:order-2">
                        <motion.div
                          key={`linux-native-${raceRun}`}
                          style={{ originX: 0 }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? row.nativeShellPct / 100 : 0 }}
                          transition={reduceMotion ? REDUCED_INSTANT : RACE_WPF_TRANSITION}
                          className="h-full w-full rounded-full bg-zinc-500/80"
                        />
                      </div>

                      <span className="font-mono-tabular order-2 text-right text-xs text-zinc-400 sm:order-3">
                        {row.nativeShell}
                      </span>
                    </div>

                    {/* Electron / Chromium Bundle (Illustrative) */}
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 sm:grid-cols-[195px_1fr_210px]">
                      <span className="flex items-center gap-2 text-xs text-zinc-400">
                        <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-600" />
                        Electron / Chromium Bundle
                      </span>

                      <div className="col-span-2 order-3 h-2 w-full overflow-hidden rounded-full bg-white/[0.04] sm:col-span-1 sm:order-2">
                        <motion.div
                          key={`linux-electron-${raceRun}`}
                          style={{ originX: 0 }}
                          initial={reduceMotion ? false : { scaleX: 0 }}
                          animate={{ scaleX: activeRun ? row.electronPct / 100 : 0 }}
                          transition={reduceMotion ? REDUCED_INSTANT : RACE_ELECTRON_TRANSITION}
                          className="h-full w-full rounded-full bg-zinc-700"
                        />
                      </div>

                      <span className="font-mono-tabular order-2 text-right text-xs text-zinc-400 sm:order-3">
                        {row.electron}
                      </span>
                    </div>
                  </div>
                </div>
              ))}

              {/* Measured Live Wayland RAM Breakdown */}
              <div className="py-6">
                <div className="flex flex-col justify-between gap-3 rounded-xl border border-white/15 bg-[#101216] px-4 py-3.5 sm:flex-row sm:items-center">
                  <div>
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="h-2 w-2 shrink-0 rounded-full bg-[#E4E4E7]" />
                      <span className="text-xs font-semibold text-zinc-100">
                        Verified Ubuntu 24.04 Wayland Sample (Sway + gtk4-layer-shell)
                      </span>
                    </div>
                    <p className="mt-1 text-xs leading-relaxed text-zinc-400">
                      Measured via <code className="font-mono-tabular text-zinc-300">/proc/&lt;pid&gt;/smaps_rollup</code>{' '}
                      running both Dock and Dynamic Island:{' '}
                      <span className="font-mono-tabular text-zinc-200">10.3 MiB</span> Private Dirty ·{' '}
                      <span className="font-mono-tabular text-zinc-200">32.5 MiB</span> PSS ·{' '}
                      <span className="font-mono-tabular text-zinc-200">42.6 MiB</span> total RSS ·{' '}
                      <span className="font-mono-tabular text-zinc-200">791 KB</span> ELF binary.
                    </p>
                  </div>
                  <span className="font-mono-tabular shrink-0 rounded-full border border-white/15 bg-white/[0.06] px-3 py-1 text-[11px] text-zinc-200">
                    Measured · v0.2.0
                  </span>
                </div>
              </div>

              {/* Linux Architecture Spec Rows */}
              {LINUX_SPEC_ROWS.map((spec) => {
                const SpecIcon =
                  spec.id === 'packaging' ? Package : spec.id === 'wayland' ? Layers : Gauge;
                return (
                  <div key={spec.id} className="py-7 last:pb-2">
                    <div className="mb-4 flex items-center justify-between gap-3">
                      <h3 className="inline-flex items-center gap-2 text-sm font-semibold tracking-[-0.01em] text-zinc-100">
                        <SpecIcon className="h-4 w-4 text-zinc-400" />
                        {spec.label}
                      </h3>
                      <span className="font-mono-tabular text-[11px] text-zinc-400">
                        v0.2.0 Spec
                      </span>
                    </div>

                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                      <div className="rounded-xl border border-white/15 bg-[#12151C] px-3.5 py-3">
                        <span className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-wider text-zinc-300">
                          <span className="h-2 w-2 shrink-0 rounded-full bg-[#E4E4E7]" />
                          ChalzDockLinux (Rust)
                        </span>
                        <p className="font-mono-tabular mt-1.5 text-xs font-semibold text-zinc-100">
                          {spec.chalz}
                        </p>
                      </div>

                      <div className="rounded-xl border border-white/10 bg-[#0D0F13] px-3.5 py-3">
                        <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-zinc-400">
                          <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-500" />
                          Native Desktop Shells
                        </span>
                        <p className="font-mono-tabular mt-1.5 text-xs text-zinc-400">
                          {spec.nativeShell}
                        </p>
                      </div>

                      <div className="rounded-xl border border-white/10 bg-[#0D0F13] px-3.5 py-3">
                        <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-wider text-zinc-400">
                          <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-600" />
                          Electron / JS Docks
                        </span>
                        <p className="font-mono-tabular mt-1.5 text-xs text-zinc-400">
                          {spec.electron}
                        </p>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>

            {/* Compact 4-item inline verification strip */}
            <div className="mt-8 grid grid-cols-1 gap-x-6 gap-y-3 border-t border-white/[0.07] pt-6 text-xs sm:grid-cols-2 lg:grid-cols-4">
              {LINUX_VERIFICATION_ITEMS.map((item) => (
                <div key={item.label} className="flex items-center gap-2 text-zinc-300">
                  {item.ok ? (
                    <Check className="h-4 w-4 shrink-0 text-[#E4E4E7]" />
                  ) : (
                    <X className="h-4 w-4 shrink-0 text-zinc-400" />
                  )}
                  <span className="font-medium leading-snug text-zinc-300">{item.label}</span>
                </div>
              ))}
            </div>

            <p className="mt-5 text-xs text-zinc-400">
              <span className="font-mono-tabular text-zinc-300">chalzdock-linux-x86_64.tar.gz</span>{' '}
              is built on Ubuntu 24.04 CI (<span className="font-mono-tabular text-zinc-300">389,464 B</span>{' '}
              including <span className="font-mono-tabular text-zinc-300">791 KB</span> ELF binary +
              GPL-3.0 LICENSE). Memory sampled live on Ubuntu 24.04 + Sway (headless Cairo renderer,{' '}
              <span className="font-mono-tabular text-zinc-300">32.5 MiB</span> PSS /{' '}
              <span className="font-mono-tabular text-zinc-300">10.3 MiB</span> Private Dirty); Native
              Desktop Shell and Electron lanes are illustrative tiers.
            </p>
          </>
        )}
      </div>
    </section>
  );
}
