import {
  useCallback,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';
import {
  AnimatePresence,
  motion,
  useMotionValue,
  useReducedMotion,
  useScroll,
  useSpring,
  useTransform,
} from 'motion/react';
import {
  Activity,
  BatteryCharging,
  ChevronLeft,
  ChevronRight,
  Clock,
  CloudMoon,
  FileOutput,
  LayoutGrid,
  Megaphone,
  QrCode,
  Sparkles,
  type LucideIcon,
} from 'lucide-react';
import {
  DOCK_BAR_CALLOUTS,
  ISLAND_STUDIO_MODULES,
  type IslandModuleId,
} from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT, SPRING_NODE } from '../lib/motionTokens';
import { BorderBeam, SpotlightCard } from './MotionPrimitives';

const MODULE_ICONS: Record<IslandModuleId, LucideIcon> = {
  hub: LayoutGrid,
  battery: BatteryCharging,
  qr: QrCode,
  ticker: Megaphone,
  ai: Sparkles,
  weather: CloudMoon,
  stats: Activity,
  converter: FileOutput,
  screentime: Clock,
};

const MAX_TILT_DEG = 4;

const studioImageVariants = {
  enter: (dir: number) => ({
    opacity: 0,
    x: dir * 18,
    scale: 0.985,
  }),
  center: {
    opacity: 1,
    x: 0,
    scale: 1,
  },
  exit: (dir: number) => ({
    opacity: 0,
    x: dir * -14,
    scale: 0.985,
  }),
};

export function FeatureShowcase() {
  const reduceMotion = useReducedMotion() ?? false;
  const [[activeIndex, direction], setActiveState] = useState<[number, number]>([0, 1]);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const dockStripRef = useRef<HTMLDivElement | null>(null);

  // Interactive 3D tilt MotionValues (zero React re-renders on pointermove)
  const rawTiltX = useMotionValue(0);
  const rawTiltY = useMotionValue(0);
  const tiltRotateX = useSpring(rawTiltX, { stiffness: 240, damping: 24, mass: 0.4 });
  const tiltRotateY = useSpring(rawTiltY, { stiffness: 240, damping: 24, mass: 0.4 });

  // Scroll-linked subtle parallax for the Liquid Glass Dock Showcase strip
  const { scrollYProgress: dockScrollProgress } = useScroll({
    target: dockStripRef,
    offset: ['start end', 'end start'],
  });
  const rawDockParallaxY = useTransform(dockScrollProgress, [0, 1], [10, -10]);
  const dockParallaxY = useSpring(rawDockParallaxY, { stiffness: 180, damping: 28, mass: 0.35 });

  const total = ISLAND_STUDIO_MODULES.length;
  const current = ISLAND_STUDIO_MODULES[activeIndex];

  const selectTab = useCallback((nextIndex: number, moveFocus = false) => {
    setActiveState(([prevIdx]) => {
      if (prevIdx === nextIndex) return [prevIdx, 1];
      return [nextIndex, nextIndex > prevIdx ? 1 : -1];
    });
    if (moveFocus) {
      tabRefs.current[nextIndex]?.focus();
    }
  }, []);

  const goPrev = useCallback(() => {
    setActiveState(([prev]) => [(prev - 1 + total) % total, -1]);
  }, [total]);

  const goNext = useCallback(() => {
    setActiveState(([prev]) => [(prev + 1) % total, 1]);
  }, [total]);

  const handleTabKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      selectTab((activeIndex - 1 + total) % total, true);
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      selectTab((activeIndex + 1) % total, true);
    } else if (e.key === 'Home') {
      e.preventDefault();
      selectTab(0, true);
    } else if (e.key === 'End') {
      e.preventDefault();
      selectTab(total - 1, true);
    }
  };

  const handleStagePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (reduceMotion || e.pointerType !== 'mouse') return;
    const el = stageRef.current;
    if (!el) return;

    const rect = el.getBoundingClientRect();
    const nx = ((e.clientX - rect.left) / rect.width) * 2 - 1;
    const ny = ((e.clientY - rect.top) / rect.height) * 2 - 1;

    const clampedY = Math.max(-1, Math.min(1, nx)) * MAX_TILT_DEG;
    const clampedX = Math.max(-1, Math.min(1, -ny)) * MAX_TILT_DEG;

    rawTiltX.set(clampedX);
    rawTiltY.set(clampedY);
  };

  const resetStageTilt = () => {
    rawTiltX.set(0);
    rawTiltY.set(0);
  };

  return (
    <section
      id="island"
      className="scroll-mt-16 border-t border-[var(--rim-hairline)] py-20 sm:py-24"
    >
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        {/* Section Header + Icon-Only Prev/Next Controls */}
        <div className="flex flex-col items-start justify-between gap-6 md:flex-row md:items-end">
          <div className="flex items-start gap-4">
            <img
              src="/brand/island.png"
              alt="ChalzDock Dynamic Island emblem"
              width={48}
              height={48}
              className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[var(--shadow-emblem)]"
            />
            <div>
              <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[var(--ink-muted)]">
                Dynamic Island
              </p>
              <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[var(--ink-primary)] sm:text-4xl">
                Dynamic Island, built native.
              </h2>
            </div>
          </div>

          <div className="flex items-center gap-2.5 self-end md:self-auto">
            <span className="font-mono-tabular text-xs text-[var(--ink-muted)]">
              {String(activeIndex + 1).padStart(2, '0')} / {String(total).padStart(2, '0')}
            </span>
            <button
              type="button"
              onClick={goPrev}
              aria-label="Previous Dynamic Island module"
              title="Previous (Left Arrow)"
              className="inline-flex h-9 w-9 items-center justify-center rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-surface-hover)] motion-safe:active:scale-95"
            >
              <ChevronLeft className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={goNext}
              aria-label="Next Dynamic Island module"
              title="Next (Right Arrow)"
              className="inline-flex h-9 w-9 items-center justify-center rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-surface-hover)] motion-safe:active:scale-95"
            >
              <ChevronRight className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Module Selector Rail (WAI-ARIA Tablist with Spring Sliding Pill) */}
        <div
          role="tablist"
          aria-label="Dynamic Island v1.8.0 modules"
          onKeyDown={handleTabKeyDown}
          className="mt-8 flex flex-wrap items-center gap-1.5 border-y border-[var(--rim-hairline)] py-3"
        >
          {ISLAND_STUDIO_MODULES.map((mod, idx) => {
            const Icon = MODULE_ICONS[mod.id];
            const selected = idx === activeIndex;
            return (
              <button
                key={mod.id}
                ref={(el) => {
                  tabRefs.current[idx] = el;
                }}
                id={`island-tab-${mod.id}`}
                role="tab"
                type="button"
                tabIndex={selected ? 0 : -1}
                aria-selected={selected}
                aria-controls={selected ? 'island-studio-panel' : undefined}
                onClick={() => selectTab(idx)}
                className={`relative inline-flex items-center gap-2 rounded-full px-3.5 py-2 text-xs font-medium transition-colors duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] motion-safe:active:scale-[0.97] ${
                  selected
                    ? 'text-[var(--tab-pill-ink)]'
                    : 'border border-transparent bg-[var(--bg-row-hover)] text-[var(--ink-muted)] hover:border-[var(--rim-hairline)] hover:bg-[var(--bg-pill-hover)] hover:text-[var(--ink-primary)]'
                }`}
              >
                {selected && (
                  <motion.span
                    layoutId="studio-tab-pill"
                    transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                    aria-hidden="true"
                    className="absolute inset-0 rounded-full bg-[var(--tab-pill-bg)] shadow-[var(--tab-pill-shadow)]"
                  />
                )}
                <Icon className="relative z-10 h-3.5 w-3.5 shrink-0" />
                <span className="relative z-10">{mod.tabLabel}</span>
              </button>
            );
          })}
        </div>

        {/* Museum-Grade Split Studio Stage */}
        <div
          id="island-studio-panel"
          role="tabpanel"
          aria-labelledby={`island-tab-${current.id}`}
          className="mt-8 grid grid-cols-1 items-center gap-8 lg:grid-cols-12 lg:gap-10"
        >
          {/* Left (7 cols): Interactive 3D Tilt Stage with BorderBeam + Directional Crossfade */}
          <div
            ref={stageRef}
            onPointerMove={handleStagePointerMove}
            onPointerLeave={resetStageTilt}
            onPointerCancel={resetStageTilt}
            style={reduceMotion ? undefined : { perspective: 1100 }}
            className="lg:col-span-7"
          >
            <motion.div
              style={
                reduceMotion
                  ? undefined
                  : {
                      rotateX: tiltRotateX,
                      rotateY: tiltRotateY,
                      transformStyle: 'preserve-3d',
                    }
              }
              className="studio-stage relative flex min-h-[300px] items-center justify-center overflow-hidden rounded-[22px] p-5 sm:min-h-[410px] sm:p-8"
            >
              <BorderBeam duration={8.5} />

              <AnimatePresence mode="wait" custom={direction}>
                <motion.img
                  key={current.src}
                  custom={direction}
                  variants={studioImageVariants}
                  initial={reduceMotion ? false : 'enter'}
                  animate="center"
                  exit={reduceMotion ? { opacity: 0 } : 'exit'}
                  transition={
                    reduceMotion ? REDUCED_INSTANT : { duration: 0.22, ease: EASE_OUT_STRONG }
                  }
                  src={current.src}
                  alt={current.alt}
                  width={current.width}
                  height={current.height}
                  className="relative z-10 max-h-[380px] w-auto max-w-full rounded-[16px] border border-[var(--rim-screen)] object-contain shadow-[var(--shadow-screen)]"
                />
              </AnimatePresence>
            </motion.div>
          </div>

          {/* Right (5 cols): Editorial Module Specification */}
          <div className="flex flex-col justify-center lg:col-span-5">
            <div className="flex items-center gap-3">
              <img
                src={current.brandSrc}
                alt=""
                width={32}
                height={32}
                className="h-8 w-8 rounded-[9px] border border-[var(--rim-subtle)] object-cover"
              />
              <span className="font-mono-tabular rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] px-2.5 py-1 text-[11px] text-[var(--ink-badge)] shadow-[var(--shadow-glass-btn)]">
                {current.badge}
              </span>
            </div>

            <h3 className="mt-5 text-2xl font-bold tracking-[-0.025em] text-[var(--ink-primary)] sm:text-[26px]">
              {current.title}
            </h3>

            <p className="mt-3 text-sm leading-relaxed text-[var(--ink-muted)]">{current.summary}</p>

            <ul className="mt-6 space-y-3 border-t border-[var(--rim-hairline)] pt-5">
              {current.highlights.map((line) => (
                <li
                  key={line}
                  className="flex items-start gap-2.5 text-[13px] leading-relaxed text-[var(--ink-secondary)]"
                >
                  <span
                    aria-hidden="true"
                    className="mt-[7px] h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ink-platinum)]"
                  />
                  <span>{line}</span>
                </li>
              ))}
            </ul>
          </div>
        </div>

        {/* Liquid Glass Dock Bar Showcase Strip */}
        <div ref={dockStripRef} className="mt-16 border-t border-[var(--rim-hairline)] pt-14">
          <div className="flex flex-col items-start justify-between gap-4 sm:flex-row sm:items-end">
            <div className="flex items-center gap-3.5">
              <img
                src="/brand/dock.png"
                alt="ChalzDock Bar emblem"
                width={40}
                height={40}
                className="h-10 w-10 shrink-0 rounded-[11px] shadow-[var(--shadow-emblem)]"
              />
              <div>
                <h3 className="text-lg font-semibold tracking-[-0.02em] text-[var(--ink-primary)] sm:text-xl">
                  Liquid Glass Dock Bar
                </h3>
                <p className="mt-0.5 text-xs text-[var(--ink-muted)]">
                  Apps, Control Center, telemetry, tray, and stacks on one swapchain.
                </p>
              </div>
            </div>
            <span className="font-mono-tabular text-[11px] text-[var(--ink-muted)]">
              Native DPI · DirectComposition
            </span>
          </div>

          <SpotlightCard
            spotSize={360}
            className="studio-stage mt-6 rounded-[18px] p-3 sm:p-4"
          >
            <motion.div style={reduceMotion ? undefined : { y: dockParallaxY }}>
              <img
                src="/screens/v170_dock_bar.png"
                alt="ChalzDock v1.8.0 full-width Liquid Glass Dock Bar running live on Windows 11"
                width={1366}
                height={96}
                className="block h-auto w-full rounded-[12px] border border-[var(--rim-subtle)]"
              />
            </motion.div>
          </SpotlightCard>

          <div className="mt-6 grid grid-cols-1 border-y border-[var(--rim-hairline)] sm:grid-cols-2 lg:grid-cols-3">
            {DOCK_BAR_CALLOUTS.map((item, idx) => {
              const isBottomRowLg = idx >= 3;
              const isRightColLg = idx % 3 === 2;
              const isRightColSm = idx % 2 === 1;
              return (
                <div
                  key={item.label}
                  className={`px-4 py-4 sm:px-5 ${
                    !isBottomRowLg
                      ? 'border-b border-[var(--rim-hairline)]'
                      : 'border-b border-[var(--rim-hairline)] lg:border-b-0'
                  } ${!isRightColLg ? 'lg:border-r lg:border-[var(--rim-hairline)]' : ''} ${
                    !isRightColSm ? 'sm:border-r sm:border-[var(--rim-hairline)] lg:border-r-0' : ''
                  }`}
                >
                  <p className="text-[13px] font-semibold text-[var(--ink-primary)]">{item.label}</p>
                  <p className="mt-1 text-xs leading-relaxed text-[var(--ink-muted)]">{item.detail}</p>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </section>
  );
}
