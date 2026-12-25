import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { AnimatePresence, motion, useInView, useReducedMotion } from 'motion/react';
import {
  Activity,
  BatteryCharging,
  ChevronLeft,
  ChevronRight,
  Clock,
  CloudMoon,
  FileOutput,
  Flame,
  LayoutGrid,
  Megaphone,
  PanelBottom,
  QrCode,
  Sparkles,
  SquareDashedTopSolid,
  type LucideIcon,
} from 'lucide-react';
import {
  DOCK_BAR_CALLOUTS,
  SHOWCASE_MODULES,
  type ShowcaseId,
  type ShowcaseModule,
} from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT, SPRING_SLIDE, waveDelay } from '../lib/motionTokens';
import { Reveal, SectionHeader } from './MotionPrimitives';

const MODULE_ICONS: Record<ShowcaseId, LucideIcon> = {
  hub: LayoutGrid,
  pulse: Flame,
  style: SquareDashedTopSolid,
  dock: PanelBottom,
  battery: BatteryCharging,
  qr: QrCode,
  ticker: Megaphone,
  ai: Sparkles,
  weather: CloudMoon,
  stats: Activity,
  converter: FileOutput,
  screentime: Clock,
};

/** `dir` is 1 or -1 for pointer changes, 0 for keyboard changes (those only fade). */
const shotVariants = {
  enter: (dir: number) => ({
    opacity: 0,
    transform: `translateX(${dir * 36}px) scale(${dir === 0 ? 1 : 0.97})`,
  }),
  center: { opacity: 1, transform: 'translateX(0px) scale(1)' },
  exit: (dir: number) => ({
    opacity: 0,
    transform: `translateX(${dir * -22}px) scale(${dir === 0 ? 1 : 0.985})`,
    transition: { duration: 0.16, ease: EASE_OUT_STRONG },
  }),
};

const copyVariants = {
  enter: { opacity: 0, transform: 'translateY(8px)' },
  center: { opacity: 1, transform: 'translateY(0px)' },
};

function Shot({ mod }: { mod: ShowcaseModule }) {
  if (mod.webp) {
    return (
      <picture>
        <source srcSet={mod.webp} type="image/webp" />
        <img
          src={mod.src}
          alt={mod.alt}
          width={mod.width}
          height={mod.height}
          draggable={false}
          className="absolute inset-0 h-full w-full object-cover"
        />
      </picture>
    );
  }
  return (
    <img
      src={mod.src}
      alt={mod.alt}
      width={mod.width}
      height={mod.height}
      draggable={false}
      className="h-auto max-h-[86%] w-auto max-w-[92%] rounded-[14px] border border-white/10 object-contain shadow-[0_26px_70px_rgba(0,0,0,0.7)] sm:max-w-[88%]"
    />
  );
}

export function FeatureShowcase() {
  const reduceMotion = useReducedMotion() ?? false;
  const [[activeIndex, direction], setActive] = useState<[number, number]>([0, 0]);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const railRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const nearStage = useInView(stageRef, { once: true, margin: '300px' });

  const total = SHOWCASE_MODULES.length;
  const current = SHOWCASE_MODULES[activeIndex];

  // Fetch the other captures once the section is close, so a switch never fades in a blank.
  useEffect(() => {
    if (!nearStage) return;
    SHOWCASE_MODULES.forEach((mod) => {
      new Image().src = mod.webp ?? mod.src;
    });
  }, [nearStage]);

  const select = useCallback(
    (next: number, dir: number, viaKeyboard = false) => {
      setActive([next, viaKeyboard ? 0 : dir]);
      const tab = tabRefs.current[next];
      const rail = railRef.current;
      if (viaKeyboard) tab?.focus({ preventScroll: true });
      // Scroll the rail itself; scrollIntoView would also move the page.
      if (tab && rail && rail.scrollWidth > rail.clientWidth) {
        rail.scrollTo({
          left: tab.offsetLeft - (rail.clientWidth - tab.offsetWidth) / 2,
          behavior: reduceMotion || viaKeyboard ? 'auto' : 'smooth',
        });
      }
    },
    [reduceMotion]
  );

  const step = (delta: 1 | -1, viaKeyboard = false) =>
    select((activeIndex + delta + total) % total, delta, viaKeyboard);

  const handleKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowRight') step(1, true);
    else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') step(-1, true);
    else if (e.key === 'Home') select(0, 0, true);
    else if (e.key === 'End') select(total - 1, 0, true);
    else return;
    e.preventDefault();
  };

  const shotTransition = reduceMotion
    ? { duration: 0.15 }
    : direction === 0
      ? { duration: 0.12, ease: EASE_OUT_STRONG }
      : { duration: 0.42, ease: EASE_OUT_STRONG };

  return (
    <section id="island" className="scroll-mt-12 py-20 sm:py-28">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <SectionHeader emblem="/brand/island.png" title="Everything lives in the Island." />

        <Reveal className="grid gap-5 lg:grid-cols-[212px_minmax(0,1fr)] lg:gap-7">
          <div
            ref={railRef}
            role="tablist"
            aria-label="ChalzDock features"
            onKeyDown={handleKeyDown}
            className="showcase-rail relative -mx-4 flex gap-1 overflow-x-auto px-4 py-1 sm:-mx-6 sm:px-6 lg:mx-0 lg:flex-col lg:gap-0.5 lg:overflow-visible lg:px-0 lg:py-0"
          >
            {SHOWCASE_MODULES.map((mod, idx) => {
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
                  aria-controls="island-studio-panel"
                  onClick={() => select(idx, idx >= activeIndex ? 1 : -1)}
                  className={`press relative inline-flex shrink-0 items-center gap-2.5 whitespace-nowrap rounded-full px-3.5 py-2.5 text-[13px] font-medium lg:w-full lg:rounded-xl ${
                    selected
                      ? 'text-[var(--tab-pill-ink)]'
                      : 'text-[var(--ink-muted)] hover:bg-[var(--bg-pill-hover)] hover:text-[var(--ink-primary)]'
                  }`}
                >
                  {selected && (
                    <motion.span
                      layoutId="showcase-tab-pill"
                      transition={reduceMotion ? REDUCED_INSTANT : SPRING_SLIDE}
                      aria-hidden="true"
                      className="absolute inset-0 rounded-[inherit] bg-[var(--tab-pill-bg)] shadow-[var(--tab-pill-shadow)]"
                    />
                  )}
                  <Icon className="relative z-10 h-4 w-4 shrink-0" aria-hidden="true" />
                  <span className="relative z-10">{mod.tabLabel}</span>
                  {mod.isNew && (
                    <span className="relative z-10 text-[11px] font-medium lg:ml-auto">
                      New
                    </span>
                  )}
                </button>
              );
            })}
          </div>

          <div
            id="island-studio-panel"
            role="tabpanel"
            tabIndex={0}
            aria-labelledby={`island-tab-${current.id}`}
            className="min-w-0 rounded-[24px]"
          >
            <div ref={stageRef} className="screen-stage relative aspect-[16/10] overflow-hidden rounded-[24px]">
              <AnimatePresence initial={false} custom={direction}>
                <motion.div
                  key={current.id}
                  custom={direction}
                  variants={
                    reduceMotion
                      ? { enter: { opacity: 0 }, center: { opacity: 1 }, exit: { opacity: 0 } }
                      : shotVariants
                  }
                  initial="enter"
                  animate="center"
                  exit="exit"
                  transition={shotTransition}
                  className="absolute inset-0 flex items-center justify-center"
                >
                  <Shot mod={current} />
                </motion.div>
              </AnimatePresence>
            </div>

            <div className="mt-5 flex items-start justify-between gap-5 sm:mt-6">
              <motion.div
                key={current.id}
                variants={reduceMotion ? { enter: { opacity: 0 }, center: { opacity: 1 } } : copyVariants}
                initial="enter"
                animate="center"
                transition={
                  reduceMotion
                    ? { duration: 0.15 }
                    : { duration: direction === 0 ? 0.12 : 0.32, delay: direction === 0 ? 0 : 0.06, ease: EASE_OUT_STRONG }
                }
                className="min-w-0 sm:min-h-[132px]"
              >
                <h3 className="text-xl font-bold tracking-[-0.025em] text-[var(--ink-primary)] sm:text-2xl">
                  {current.title}
                </h3>
                <p className="mt-1.5 max-w-2xl text-[15px] leading-relaxed text-[var(--ink-muted)]">
                  {current.summary}
                </p>
                <ul className="mt-3 flex flex-col gap-1.5 text-[13px] text-[var(--ink-secondary)] sm:flex-row sm:flex-wrap sm:gap-x-6">
                  {current.highlights.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </motion.div>

              <div className="hidden shrink-0 gap-2 sm:flex">
                {([[-1, 'Previous feature', ChevronLeft], [1, 'Next feature', ChevronRight]] as const).map(
                  ([delta, label, Icon]) => (
                    <button
                      key={label}
                      type="button"
                      onClick={() => step(delta)}
                      aria-label={label}
                      title={label}
                      className="press inline-flex h-10 w-10 items-center justify-center rounded-full border border-[var(--rim-control)] bg-[var(--bg-surface)] text-[var(--ink-platinum)] shadow-[var(--shadow-glass-btn)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-surface-hover)]"
                    >
                      <Icon className="h-4 w-4" aria-hidden="true" />
                    </button>
                  )
                )}
              </div>
            </div>
          </div>
        </Reveal>

        <dl className="mt-16 grid grid-cols-1 gap-x-10 gap-y-7 border-t border-[var(--rim-hairline)] pt-10 sm:mt-20 sm:grid-cols-2 lg:grid-cols-3">
          {DOCK_BAR_CALLOUTS.map((item, idx) => (
            <Reveal key={item.label} delay={waveDelay(idx)} distance={10}>
              <dt className="text-[15px] font-semibold tracking-[-0.01em] text-[var(--ink-primary)]">
                {item.label}
              </dt>
              <dd className="mt-1 text-[13px] leading-relaxed text-[var(--ink-muted)]">{item.detail}</dd>
            </Reveal>
          ))}
        </dl>
      </div>
    </section>
  );
}
