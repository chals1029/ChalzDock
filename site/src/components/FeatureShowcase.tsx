import { useCallback, useRef, useState, type KeyboardEvent } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import {
  Activity,
  ChevronLeft,
  ChevronRight,
  Clock,
  CloudMoon,
  FileOutput,
  LayoutGrid,
  Megaphone,
  Sparkles,
  type LucideIcon,
} from 'lucide-react';
import {
  DOCK_BAR_CALLOUTS,
  ISLAND_STUDIO_MODULES,
  type IslandModuleId,
} from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT } from '../lib/motionTokens';

const MODULE_ICONS: Record<IslandModuleId, LucideIcon> = {
  hub: LayoutGrid,
  ai: Sparkles,
  weather: CloudMoon,
  stats: Activity,
  converter: FileOutput,
  screentime: Clock,
  ticker: Megaphone,
};

export function FeatureShowcase() {
  const reduceMotion = useReducedMotion() ?? false;
  const [activeIndex, setActiveIndex] = useState(0);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const total = ISLAND_STUDIO_MODULES.length;
  const current = ISLAND_STUDIO_MODULES[activeIndex];

  const selectTab = useCallback((nextIndex: number, moveFocus = false) => {
    setActiveIndex(nextIndex);
    if (moveFocus) {
      tabRefs.current[nextIndex]?.focus();
    }
  }, []);

  const goPrev = useCallback(() => {
    setActiveIndex((prev) => (prev - 1 + total) % total);
  }, [total]);

  const goNext = useCallback(() => {
    setActiveIndex((prev) => (prev + 1) % total);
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

  return (
    <section
      id="island"
      className="scroll-mt-16 border-t border-white/[0.08] py-20 sm:py-24"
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
              className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[0_12px_30px_rgba(0,0,0,0.62)]"
            />
            <div>
              <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[#9EA3B0]">
                Dynamic Island v1.7.0 Studio
              </p>
              <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[#F4F4F5] sm:text-4xl">
                Seven native modules, one glass surface.
              </h2>
            </div>
          </div>

          <div className="flex items-center gap-2.5 self-end md:self-auto">
            <span className="font-mono-tabular text-xs text-[#9EA3B0]">
              {String(activeIndex + 1).padStart(2, '0')} / {String(total).padStart(2, '0')}
            </span>
            <button
              type="button"
              onClick={goPrev}
              aria-label="Previous Dynamic Island module"
              title="Previous (Left Arrow)"
              className="inline-flex h-9 w-9 items-center justify-center rounded-full border border-white/[0.11] bg-[#0E1015] text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-[#171A22] motion-safe:active:scale-95"
            >
              <ChevronLeft className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={goNext}
              aria-label="Next Dynamic Island module"
              title="Next (Right Arrow)"
              className="inline-flex h-9 w-9 items-center justify-center rounded-full border border-white/[0.11] bg-[#0E1015] text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-[#171A22] motion-safe:active:scale-95"
            >
              <ChevronRight className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Module Selector Rail */}
        <div
          role="tablist"
          aria-label="Dynamic Island v1.7.0 modules"
          onKeyDown={handleTabKeyDown}
          className="mt-8 flex flex-wrap items-center gap-1.5 border-y border-white/[0.08] py-3"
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
                className={`inline-flex items-center gap-2 rounded-full px-3.5 py-2 text-xs font-medium transition-[background-color,color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] motion-safe:active:scale-[0.97] ${
                  selected
                    ? 'bg-[#E4E4E7] text-[#08090B] shadow-[0_6px_18px_rgba(0,0,0,0.35)]'
                    : 'border border-transparent bg-white/[0.02] text-[#9EA3B0] hover:border-white/[0.08] hover:bg-white/[0.05] hover:text-[#F4F4F5]'
                }`}
              >
                <Icon className="h-3.5 w-3.5 shrink-0" />
                <span>{mod.tabLabel}</span>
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
          {/* Left (7 cols): Crisp Real Capture on Dark Studio Plinth */}
          <div className="studio-stage relative flex min-h-[300px] items-center justify-center overflow-hidden rounded-[22px] p-5 sm:min-h-[410px] sm:p-8 lg:col-span-7">
            <AnimatePresence mode="wait">
              <motion.img
                key={current.src}
                src={current.src}
                alt={current.alt}
                width={current.width}
                height={current.height}
                initial={reduceMotion ? false : { opacity: 0, scale: 0.98 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={reduceMotion ? { opacity: 0 } : { opacity: 0, scale: 0.98 }}
                transition={
                  reduceMotion ? REDUCED_INSTANT : { duration: 0.2, ease: EASE_OUT_STRONG }
                }
                className="max-h-[380px] w-auto max-w-full rounded-[16px] border border-white/[0.12] object-contain shadow-[0_26px_70px_rgba(0,0,0,0.78)]"
              />
            </AnimatePresence>
          </div>

          {/* Right (5 cols): Editorial Module Specification */}
          <div className="flex flex-col justify-center lg:col-span-5">
            <div className="flex items-center gap-3">
              <img
                src={current.brandSrc}
                alt=""
                width={32}
                height={32}
                className="h-8 w-8 rounded-[9px] border border-white/[0.09] object-cover"
              />
              <span className="font-mono-tabular rounded-full border border-white/[0.1] bg-[#0E1015] px-2.5 py-1 text-[11px] text-[#C4C7D0]">
                {current.badge}
              </span>
            </div>

            <h3 className="mt-5 text-2xl font-bold tracking-[-0.025em] text-[#F4F4F5] sm:text-[26px]">
              {current.title}
            </h3>

            <p className="font-mono-tabular mt-2 text-xs text-[#E4E4E7]/85">{current.eyebrow}</p>

            <p className="mt-4 text-sm leading-relaxed text-[#9EA3B0]">{current.summary}</p>

            <ul className="mt-6 space-y-3 border-t border-white/[0.08] pt-5">
              {current.highlights.map((line) => (
                <li
                  key={line}
                  className="flex items-start gap-2.5 text-[13px] leading-relaxed text-[#D4D4D8]"
                >
                  <span
                    aria-hidden="true"
                    className="mt-[7px] h-1.5 w-1.5 shrink-0 rounded-full bg-[#E4E4E7]"
                  />
                  <span>{line}</span>
                </li>
              ))}
            </ul>
          </div>
        </div>

        {/* Liquid Glass Dock Bar Showcase Strip */}
        <div className="mt-16 border-t border-white/[0.08] pt-14">
          <div className="flex flex-col items-start justify-between gap-4 sm:flex-row sm:items-end">
            <div className="flex items-center gap-3.5">
              <img
                src="/brand/dock.png"
                alt="ChalzDock Bar emblem"
                width={40}
                height={40}
                className="h-10 w-10 shrink-0 rounded-[11px] shadow-[0_10px_24px_rgba(0,0,0,0.55)]"
              />
              <div>
                <h3 className="text-lg font-semibold tracking-[-0.02em] text-[#F4F4F5] sm:text-xl">
                  Liquid Glass Dock Bar
                </h3>
                <p className="mt-0.5 text-xs text-[#9EA3B0]">
                  Start, Spotlight, pinned &amp; active apps, Control Center, live CPU/RAM/GPU, Clock, Tray, Stacks, and Recycle Bin.
                </p>
              </div>
            </div>
            <span className="font-mono-tabular text-[11px] text-[#9EA3B0]">
              Single DirectComposition Swapchain · Native DPI
            </span>
          </div>

          <div className="studio-stage mt-6 overflow-hidden rounded-[18px] p-3 sm:p-4">
            <img
              src="/screens/v170_dock_bar.png"
              alt="ChalzDock v1.7.0 full-width Liquid Glass Dock Bar running live on Windows 11"
              width={1366}
              height={96}
              className="block h-auto w-full rounded-[12px] border border-white/[0.09]"
            />
          </div>

          <div className="mt-6 grid grid-cols-1 border-y border-white/[0.08] sm:grid-cols-2 lg:grid-cols-3">
            {DOCK_BAR_CALLOUTS.map((item, idx) => {
              const isBottomRowLg = idx >= 3;
              const isRightColLg = idx % 3 === 2;
              const isRightColSm = idx % 2 === 1;
              return (
                <div
                  key={item.label}
                  className={`px-4 py-4 sm:px-5 ${
                    !isBottomRowLg
                      ? 'border-b border-white/[0.08]'
                      : 'border-b border-white/[0.08] lg:border-b-0'
                  } ${!isRightColLg ? 'lg:border-r lg:border-white/[0.08]' : ''} ${
                    !isRightColSm ? 'sm:border-r sm:border-white/[0.08] lg:border-r-0' : ''
                  }`}
                >
                  <p className="text-[13px] font-semibold text-[#F4F4F5]">{item.label}</p>
                  <p className="mt-1 text-xs leading-relaxed text-[#9EA3B0]">{item.detail}</p>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </section>
  );
}
