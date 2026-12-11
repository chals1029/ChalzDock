import { useEffect, useRef, useState } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import {
  Activity,
  BellOff,
  Calendar,
  Check,
  Copy,
  Download,
  ExternalLink,
  HardDrive,
  Layers,
  LayoutGrid,
  Monitor,
  Pipette,
  Scissors,
  Sliders,
  Sparkles,
  Terminal,
  type LucideIcon,
} from 'lucide-react';
import {
  LINUX_INSTALL_COMMANDS,
  LINUX_RELEASE,
  V130_HIGHLIGHTS,
  type LinuxDistroId,
  type PlatformId,
} from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT, SPRING_NODE } from '../lib/motionTokens';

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
  'preview-controls': Monitor,
  'color-picker': Pipette,
  'region-snip': Scissors,
  'pill-huds': Sparkles,
  'focus-update': BellOff,
  'edges-stacks': Layers,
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
        alt: 'ChalzDock Dynamic Island AI Quota tracking Antigravity, Codex, and Claude usage',
        caption: 'Live Antigravity, Codex, and Claude usage rings in one compact view.',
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

interface FeatureShowcaseProps {
  platform: PlatformId;
}

export function FeatureShowcase({ platform }: FeatureShowcaseProps) {
  const reduceMotion = useReducedMotion() ?? false;
  const [activeIndex, setActiveIndex] = useState<Record<PanelId, 0 | 1>>({
    stats: 0,
    island: 0,
    tray: 0,
    settings: 0,
  });
  const [distro, setDistro] = useState<LinuxDistroId>('arch');
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [copyErrorKey, setCopyErrorKey] = useState<string | null>(null);
  const copyTimerRef = useRef<number | null>(null);
  const copyTokenRef = useRef(0);
  const tabRefs = useRef<Partial<Record<LinuxDistroId, HTMLButtonElement | null>>>({});

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTokenRef.current += 1;
    };
  }, []);

  const currentDistro =
    LINUX_INSTALL_COMMANDS.find((item) => item.id === distro) ?? LINUX_INSTALL_COMMANDS[0];

  const selectDistro = (nextId: LinuxDistroId, moveFocus = false) => {
    setDistro(nextId);
    setCopiedKey(null);
    setCopyErrorKey(null);
    copyTokenRef.current += 1;
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }
    if (moveFocus) {
      tabRefs.current[nextId]?.focus();
    }
  };

  const handleTabKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>, index: number) => {
    const count = LINUX_INSTALL_COMMANDS.length;
    let nextIndex: number | null = null;

    if (event.key === 'ArrowRight') {
      nextIndex = (index + 1) % count;
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (index - 1 + count) % count;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = count - 1;
    }

    if (nextIndex !== null) {
      event.preventDefault();
      selectDistro(LINUX_INSTALL_COMMANDS[nextIndex].id, true);
    }
  };

  const handleCopy = async (field: 'deps' | 'run', text: string) => {
    const key = `${distro}:${field}`;
    const token = ++copyTokenRef.current;

    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }

    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('Clipboard unavailable');
      }
      await navigator.clipboard.writeText(text);
      if (copyTokenRef.current !== token) return;
      setCopyErrorKey(null);
      setCopiedKey(key);
      copyTimerRef.current = window.setTimeout(() => {
        if (copyTokenRef.current !== token) return;
        setCopiedKey(null);
        copyTimerRef.current = null;
      }, 1800);
    } catch {
      if (copyTokenRef.current !== token) return;
      setCopiedKey(null);
      setCopyErrorKey(key);
      copyTimerRef.current = window.setTimeout(() => {
        if (copyTokenRef.current !== token) return;
        setCopyErrorKey(null);
        copyTimerRef.current = null;
      }, 2200);
    }
  };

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
              Real Direct2D captures from ChalzDock&apos;s core modules, v1.3.0 desktop tools, and
              Wayland quick-start.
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

        {/* v1.3.0 Capabilities Grid (Hairline Grid, Zero Nested Cards) */}
        <div className="mt-16">
          <div className="mb-5 flex flex-wrap items-baseline justify-between gap-2">
            <h3 className="text-lg font-semibold tracking-[-0.02em] text-zinc-100">
              Windows v1.3.0 Capabilities
            </h3>
            <span className="font-mono-tabular text-[11px] text-zinc-400">
              D3D11 HLSL Liquid Glass · 373/373 Tests
            </span>
          </div>

          <div className="grid grid-cols-1 border-y border-white/[0.08] sm:grid-cols-2 lg:grid-cols-3">
            {V130_HIGHLIGHTS.map((item, idx) => {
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

        {/* Linux Wayland Quick-Start Panel */}
        <div
          id="linux-quickstart"
          className={`mt-14 scroll-mt-24 rounded-2xl border p-6 transition-[border-color,background-color] duration-200 ease-[cubic-bezier(0.23,1,0.32,1)] sm:p-7 ${
            platform === 'linux'
              ? 'border-white/20 bg-[#11141B]'
              : 'border-white/[0.09] bg-[#0D0F14]'
          }`}
        >
          <div className="flex flex-col justify-between gap-4 sm:flex-row sm:items-center">
            <div className="flex items-center gap-3">
              <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl border border-white/10 bg-[#161920] text-[#E4E4E7]">
                <Terminal className="h-4 w-4" />
              </div>
              <div>
                <h3 className="text-base font-semibold tracking-[-0.01em] text-zinc-100">
                  Linux Wayland Quick-Start
                </h3>
                <p className="text-xs text-zinc-400">
                  Hyprland, Sway, River, Plasma Wayland · Shared{' '}
                  <code className="font-mono-tabular text-zinc-300">~/.config/chalzdock/config.json</code>
                </p>
              </div>
            </div>

            <div
              role="tablist"
              aria-label="Linux distribution install commands"
              className="inline-flex max-w-full flex-wrap shrink-0 self-start rounded-full border border-white/10 bg-[#0A0B0F] p-1 sm:self-auto"
            >
              {LINUX_INSTALL_COMMANDS.map((item, index) => {
                const active = distro === item.id;
                return (
                  <button
                    key={item.id}
                    ref={(el) => {
                      tabRefs.current[item.id] = el;
                    }}
                    id={`distro-tab-${item.id}`}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    aria-controls={`distro-panel-${item.id}`}
                    tabIndex={active ? 0 : -1}
                    onClick={() => selectDistro(item.id)}
                    onKeyDown={(e) => handleTabKeyDown(e, index)}
                    className={`relative rounded-full px-3.5 py-1 text-xs font-medium transition-colors duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#E4E4E7] ${
                      active ? 'text-[#08090B]' : 'text-zinc-400 hover:text-zinc-100'
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="linux-distro-pill"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                        aria-hidden="true"
                        className="absolute inset-0 rounded-full bg-[#E4E4E7]"
                      />
                    )}
                    <span className="relative z-10">{item.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Distro Tabpanel */}
          <div
            role="tabpanel"
            id={`distro-panel-${currentDistro.id}`}
            aria-labelledby={`distro-tab-${currentDistro.id}`}
            tabIndex={0}
            className="mt-5 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-[#E4E4E7]"
          >
            <div className="space-y-3">
              {/* Step 1: System Dependencies */}
              {(() => {
                const depsKey = `${currentDistro.id}:deps`;
                const isCopied = copiedKey === depsKey;
                const isError = copyErrorKey === depsKey;
                return (
                  <div className="flex items-start justify-between gap-3 rounded-xl border border-white/[0.07] bg-[#08090B]/90 px-4 py-3">
                    <div className="min-w-0 flex-1">
                      <span className="font-mono-tabular block text-[10px] uppercase tracking-wider text-zinc-500">
                        1 · System dependencies ({currentDistro.label})
                      </span>
                      <code className="font-mono-tabular mt-1 block overflow-x-auto whitespace-nowrap text-xs text-zinc-200">
                        {currentDistro.depsCmd}
                      </code>
                      {isError && (
                        <span className="font-mono-tabular mt-1 block text-[11px] text-zinc-400">
                          Copy failed — clipboard permission blocked
                        </span>
                      )}
                    </div>
                    <button
                      type="button"
                      onClick={() => handleCopy('deps', currentDistro.depsCmd)}
                      aria-label={`Copy ${currentDistro.label} dependency command`}
                      title={isCopied ? 'Copied' : isError ? 'Copy failed' : 'Copy command'}
                      className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-white/10 bg-white/[0.04] text-zinc-300 transition-[background-color,border-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-white/[0.08] hover:text-white motion-safe:active:scale-95"
                    >
                      {isCopied ? (
                        <Check className="h-3.5 w-3.5 text-[#E4E4E7]" />
                      ) : (
                        <Copy className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>
                );
              })()}

              {/* Step 2: Download & Run */}
              {(() => {
                const runKey = `${currentDistro.id}:run`;
                const isCopied = copiedKey === runKey;
                const isError = copyErrorKey === runKey;
                return (
                  <div className="flex items-start justify-between gap-3 rounded-xl border border-white/[0.07] bg-[#08090B]/90 px-4 py-3">
                    <div className="min-w-0 flex-1">
                      <span className="font-mono-tabular block text-[10px] uppercase tracking-wider text-zinc-500">
                        2 · Fetch release tarball ({LINUX_RELEASE.sizeLabel}) &amp; launch
                      </span>
                      <code className="font-mono-tabular mt-1 block overflow-x-auto whitespace-nowrap text-xs text-zinc-200">
                        {currentDistro.runCmd}
                      </code>
                      {isError && (
                        <span className="font-mono-tabular mt-1 block text-[11px] text-zinc-400">
                          Copy failed — clipboard permission blocked
                        </span>
                      )}
                    </div>
                    <button
                      type="button"
                      onClick={() => handleCopy('run', currentDistro.runCmd)}
                      aria-label="Copy Linux tarball launch command"
                      title={isCopied ? 'Copied' : isError ? 'Copy failed' : 'Copy command'}
                      className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-white/10 bg-white/[0.04] text-zinc-300 transition-[background-color,border-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-white/[0.08] hover:text-white motion-safe:active:scale-95"
                    >
                      {isCopied ? (
                        <Check className="h-3.5 w-3.5 text-[#E4E4E7]" />
                      ) : (
                        <Copy className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>
                );
              })()}
            </div>

            <div className="mt-4 flex flex-col justify-between gap-3 pt-1 sm:flex-row sm:items-center">
              <p className="text-xs text-zinc-400">{currentDistro.note}</p>
              <div className="flex shrink-0 flex-wrap items-center gap-2">
                <a
                  href={LINUX_RELEASE.downloadUrl}
                  download={LINUX_RELEASE.fileName}
                  className="inline-flex items-center gap-1.5 rounded-full bg-[#E4E4E7] px-3.5 py-1.5 text-xs font-semibold text-[#08090B] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.97]"
                >
                  <Download className="h-3.5 w-3.5 stroke-[2.2]" />
                  <span>Download .tar.gz</span>
                </a>
                <a
                  href={LINUX_RELEASE.repoUrl}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="inline-flex items-center gap-1.5 rounded-full border border-white/12 bg-white/[0.04] px-3.5 py-1.5 text-xs font-medium text-zinc-200 transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-white/[0.08] motion-safe:active:scale-[0.97]"
                >
                  <span>ChalzDockLinux</span>
                  <ExternalLink className="h-3 w-3" />
                </a>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
