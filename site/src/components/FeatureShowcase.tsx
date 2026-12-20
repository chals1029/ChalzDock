import { useState } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import {
  Activity,
  AppWindow,
  Calendar,
  Download,
  HardDrive,
  Layers,
  LayoutGrid,
  Mic,
  Monitor,
  ScanText,
  Sliders,
  Sparkles,
  type LucideIcon,
} from 'lucide-react';
import { V150_HIGHLIGHTS } from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT } from '../lib/motionTokens';

type PanelId = 'stats' | 'island' | 'tray' | 'settings';

interface ShowcaseView {
  key: string;
  label: string;
  icon: LucideIcon;
  src: string;
  alt: string;
  caption: string;
}

interface ShowcasePanel {
  id: PanelId;
  title: string;
  brandSrc: string;
  borderClass: string;
  views: [ShowcaseView, ShowcaseView];
}

const HIGHLIGHT_ICONS: Record<string, LucideIcon> = {
  'alt-tab-3d': AppWindow,
  'modular-widgets': LayoutGrid,
  'mic-privacy': Mic,
  'win10-tray-update': Download,
  'ocr-extract': ScanText,
  'preview-controls': Monitor,
};

const SHOWCASE_PANELS: ShowcasePanel[] = [
  {
    id: 'stats',
    title: 'System Monitor & Safe Storage',
    brandSrc: '/brand/scan.png',
    borderClass: 'border-b border-white/[0.08] md:border-r',
    views: [
      {
        key: 'monitor',
        label: 'Show System Monitor',
        icon: Activity,
        src: '/screens/stats_monitor.png',
        alt: 'ChalzDock System Monitor showing CPU, RAM, GPU rings, battery health, and top memory',
        caption: 'Live CPU, RAM, GPU, battery health, and top memory processes.',
      },
      {
        key: 'storage',
        label: 'Show Safe Storage',
        icon: HardDrive,
        src: '/screens/stats_storage.png',
        alt: 'ChalzDock Storage Cleaner showing drive usage and allowlisted cache targets',
        caption: 'Drive usage and allowlisted Temp, Browser, and Dev cache cleaner.',
      },
    ],
  },
  {
    id: 'island',
    title: 'Dynamic Island Shelf & AI Quota',
    brandSrc: '/brand/island.png',
    borderClass: 'border-b border-white/[0.08]',
    views: [
      {
        key: 'shelf',
        label: 'Show Dynamic Island Shelf',
        icon: Layers,
        src: '/screens/island_shelf.png',
        alt: 'ChalzDock Dynamic Island Shelf for drag-and-drop files and clipboard staging',
        caption: 'Drag-and-drop file shelf and clipboard staging inside Dynamic Island.',
      },
      {
        key: 'ai',
        label: 'Show AI Quota',
        icon: Sparkles,
        src: '/screens/island_ai.png',
        alt: 'ChalzDock Dynamic Island AI Analytics tracking Claude and ChatGPT usage',
        caption: 'Live Claude and ChatGPT session analytics, activity charts, and quota bars.',
      },
    ],
  },
  {
    id: 'tray',
    title: '4-Column Tray & Calendar',
    brandSrc: '/brand/dock.png',
    borderClass: 'border-b border-white/[0.08] md:border-b-0 md:border-r',
    views: [
      {
        key: 'tray-grid',
        label: 'Show 4-Column Tray',
        icon: LayoutGrid,
        src: '/screens/tray_grid.png',
        alt: 'ChalzDock 4-column system tray grid with active tray icons',
        caption: 'Compact 4-column system tray grid with per-icon hover label and close.',
      },
      {
        key: 'calendar',
        label: 'Show Calendar & Focus Notes',
        icon: Calendar,
        src: '/screens/clock_popup.png',
        alt: 'ChalzDock Calendar and Focus Notes popup',
        caption: 'Monthly calendar and quick focus notes triggered from the dock clock.',
      },
    ],
  },
  {
    id: 'settings',
    title: 'Live Settings & Real Dock',
    brandSrc: '/brand/settings.png',
    borderClass: '',
    views: [
      {
        key: 'settings-popup',
        label: 'Show Live Settings',
        icon: Sliders,
        src: '/screens/settings_popup.png',
        alt: 'ChalzDock Settings window with Smoked Glass, Acrylic, and layout controls',
        caption: 'Smoked Glass, Acrylic, sizing, and behavior controls with instant apply.',
      },
      {
        key: 'dock-bar',
        label: 'Show Real Dock Bar',
        icon: Monitor,
        src: '/screens/dock_bar.png',
        alt: 'ChalzDock floating DirectComposition dock bar with live telemetry and clock',
        caption: 'Floating DirectComposition dock bar with live CPU/RAM/GPU and clock.',
      },
    ],
  },
];

export function FeatureShowcase() {
  const reduceMotion = useReducedMotion() ?? false;
  const [activeIndex, setActiveIndex] = useState<Record<PanelId, 0 | 1>>({
    stats: 0,
    island: 0,
    tray: 0,
    settings: 0,
  });

  return (
    <section id="features" className="border-t border-white/[0.07] py-20 sm:py-24">
      <div className="mx-auto max-w-5xl px-4">
        {/* Header */}
        <div className="mb-12 flex items-center gap-4">
          <img
            src="/brand/dock.png"
            alt="ChalzDock Modules Mascot"
            width={48}
            height={48}
            className="h-12 w-12 shrink-0 rounded-[13px] shadow-[0_10px_28px_rgba(0,0,0,0.6)]"
          />
          <div>
            <h2 className="text-2xl font-bold tracking-[-0.03em] text-zinc-100 sm:text-4xl">
              Every daily tool built into one bar.
            </h2>
            <p className="mt-1.5 text-sm text-zinc-400">
              Real Direct2D captures from ChalzDock&apos;s core modules and v1.7.0 Dynamic Island hub.
            </p>
          </div>
        </div>

        {/* Open 1px-Hairline 2x2 Showcase */}
        <div className="grid grid-cols-1 border-y border-white/[0.08] md:grid-cols-2">
          {SHOWCASE_PANELS.map((panel) => {
            const idx = activeIndex[panel.id];
            const view = panel.views[idx];

            return (
              <div
                key={panel.id}
                className={`flex flex-col justify-between p-6 sm:p-8 ${panel.borderClass}`}
              >
                <div>
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                      <img
                        src={panel.brandSrc}
                        alt=""
                        width={32}
                        height={32}
                        className="h-8 w-8 rounded-[9px]"
                      />
                      <h3 className="text-sm font-semibold tracking-[-0.01em] text-zinc-100">
                        {panel.title}
                      </h3>
                    </div>

                    <div
                      role="group"
                      aria-label={`${panel.title} view switcher`}
                      className="inline-flex shrink-0 items-center rounded-full border border-white/10 bg-[#101216] p-1"
                    >
                      {panel.views.map((option, optionIdx) => {
                        const Icon = option.icon;
                        const selected = idx === optionIdx;
                        return (
                          <button
                            key={option.key}
                            type="button"
                            onClick={() =>
                              setActiveIndex((prev) => ({
                                ...prev,
                                [panel.id]: optionIdx as 0 | 1,
                              }))
                            }
                            aria-label={option.label}
                            aria-pressed={selected}
                            title={option.label}
                            className={`inline-flex h-7 w-7 items-center justify-center rounded-full focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#E4E4E7] motion-safe:transition-[background-color,color] motion-safe:duration-150 ${
                              selected
                                ? 'bg-[#E4E4E7] text-[#08090B]'
                                : 'text-zinc-400 hover:text-zinc-100'
                            }`}
                          >
                            <Icon className="h-3.5 w-3.5" />
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  {/* Consistent Frame for Real Direct2D Captures */}
                  <div className="mt-5 flex h-[260px] w-full items-center justify-center overflow-hidden rounded-2xl border border-white/[0.08] bg-[#0B0D11]/80 p-3 sm:h-[290px]">
                    <AnimatePresence mode="wait">
                      <motion.img
                        key={view.src}
                        src={view.src}
                        alt={view.alt}
                        initial={reduceMotion ? false : { opacity: 0, scale: 0.98 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={reduceMotion ? { opacity: 0 } : { opacity: 0, scale: 0.98 }}
                        transition={
                          reduceMotion ? REDUCED_INSTANT : { duration: 0.18, ease: EASE_OUT_STRONG }
                        }
                        className="max-h-full max-w-full rounded-xl object-contain shadow-[0_14px_34px_rgba(0,0,0,0.55)]"
                      />
                    </AnimatePresence>
                  </div>
                </div>

                <p className="mt-4 text-xs text-zinc-400">{view.caption}</p>
              </div>
            );
          })}
        </div>

        {/* v1.7.0 Capabilities Grid (Hairline Grid, Zero Nested Cards) */}
        <div className="mt-16">
          <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
            <h3 className="text-lg font-semibold tracking-[-0.02em] text-zinc-100">
              Windows v1.7.0 Capabilities
            </h3>
            <span className="font-mono-tabular text-[11px] text-zinc-400">
              D3D11 HLSL Liquid Glass · 625/625 Tests
            </span>
          </div>

          <div className="grid grid-cols-1 border-y border-white/[0.08] sm:grid-cols-2 lg:grid-cols-3">
            {V150_HIGHLIGHTS.map((item, idx) => {
              const Icon = HIGHLIGHT_ICONS[item.id] ?? Sparkles;
              const isLastRowDesktop = idx >= 3;
              const isRightColDesktop = idx % 3 === 2;
              const isRightColTablet = idx % 2 === 1;

              return (
                <div
                  key={item.id}
                  className={`p-5 sm:p-6 ${
                    !isLastRowDesktop ? 'border-b border-white/[0.08]' : 'border-b border-white/[0.08] lg:border-b-0'
                  } ${!isRightColDesktop ? 'lg:border-r lg:border-white/[0.08]' : ''} ${
                    !isRightColTablet ? 'sm:border-r sm:border-white/[0.08] lg:border-r-0' : ''
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2.5">
                      <Icon className="h-4 w-4 shrink-0 text-[#E4E4E7]" />
                      <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-zinc-100">
                        {item.title}
                      </h4>
                    </div>
                    {item.shortcut && (
                      <kbd className="font-mono-tabular shrink-0 rounded border border-white/10 bg-white/[0.04] px-1.5 py-0.5 text-[10px] text-zinc-300">
                        {item.shortcut}
                      </kbd>
                    )}
                  </div>
                  <p className="mt-2.5 text-xs leading-relaxed text-zinc-400">{item.summary}</p>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </section>
  );
}
