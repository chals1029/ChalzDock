import { useState } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import {
  Activity,
  Check,
  Copy,
  Download,
  Github,
  LayoutGrid,
  Sparkles,
  type LucideIcon,
} from 'lucide-react';
import { WINDOWS_RELEASE } from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT } from '../lib/motionTokens';

type HeroPreviewId = 'hub' | 'ai' | 'stats';

interface HeroPreviewItem {
  id: HeroPreviewId;
  label: string;
  caption: string;
  src: string;
  width: number;
  height: number;
  alt: string;
  icon: LucideIcon;
}

const HERO_PREVIEWS: HeroPreviewItem[] = [
  {
    id: 'hub',
    label: 'Home Hub',
    caption: 'v1.7.0 Live Capture · 600 × 306 DIP Bento Home Hub',
    src: '/screens/v170_island_hub.png',
    width: 508,
    height: 273,
    alt: 'ChalzDock v1.7.0 Dynamic Island 11-module Bento Home Hub captured live on Windows 11',
    icon: LayoutGrid,
  },
  {
    id: 'ai',
    label: 'Codex 7D AI',
    caption: 'v1.7.0 Live Capture · ChatGPT / Codex 7D (161.5M tokens · 1,421 tool calls)',
    src: '/screens/v170_island_ai.png',
    width: 556,
    height: 370,
    alt: 'ChalzDock v1.7.0 Dynamic Island ChatGPT Codex 7D telemetry showing 161.5M tokens, 1,421 tool calls, $118.92 API-equivalent spend, and 4d streak',
    icon: Sparkles,
  },
  {
    id: 'stats',
    label: 'System Stats',
    caption: 'v1.7.0 Live Capture · Off-Thread CPU/RAM Rings, Battery & Peak Hours',
    src: '/screens/v170_island_stats.png',
    width: 556,
    height: 377,
    alt: 'ChalzDock v1.7.0 Dynamic Island System Stats showing CPU and Memory rings, CPU history, battery cycles, peak hours, and top apps',
    icon: Activity,
  },
];

async function copyTextToClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall through to execCommand fallback
    }
  }

  try {
    const input = document.createElement('textarea');
    input.value = text;
    input.setAttribute('readonly', '');
    input.style.position = 'fixed';
    input.style.opacity = '0';
    input.style.pointerEvents = 'none';
    document.body.appendChild(input);
    input.focus();
    input.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(input);
    return ok === true;
  } catch {
    return false;
  }
}

export function HeroDesktopStage() {
  const prefersReduced = useReducedMotion() ?? false;
  const [previewId, setPreviewId] = useState<HeroPreviewId>('hub');
  const [copiedSha, setCopiedSha] = useState(false);

  const activePreview = HERO_PREVIEWS.find((item) => item.id === previewId) ?? HERO_PREVIEWS[0];

  const handleCopySha = async () => {
    const copied = await copyTextToClipboard(WINDOWS_RELEASE.sha256);
    if (copied) {
      setCopiedSha(true);
      window.setTimeout(() => setCopiedSha(false), 1800);
    } else {
      setCopiedSha(false);
    }
  };

  return (
    <section
      id="top"
      className="relative mx-auto max-w-6xl px-4 pb-20 pt-24 sm:px-6 sm:pb-24 sm:pt-28"
    >
      {/* Above-the-Fold Editorial Header */}
      <div className="mx-auto max-w-4xl text-center">
        <motion.div
          initial={prefersReduced ? false : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.36, ease: EASE_OUT_STRONG }}
          className="mb-5 inline-flex items-center gap-2 rounded-full border border-white/[0.09] bg-white/[0.03] px-3 py-1"
        >
          <span className="h-1.5 w-1.5 rounded-full bg-[#E4E4E7]" />
          <span className="font-mono-tabular text-[11px] font-medium tracking-wide text-[#C4C7D0]">
            Windows 10 &amp; 11 · {WINDOWS_RELEASE.version} · 625/625 Tests
          </span>
        </motion.div>

        <motion.h1
          initial={prefersReduced ? false : { opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.42, delay: prefersReduced ? 0 : 0.04, ease: EASE_OUT_STRONG }}
          className="text-balance font-bold leading-[0.98] tracking-[-0.04em] text-[#F4F4F5]"
          style={{ fontSize: 'clamp(2.35rem, 5.4vw, 4.75rem)' }}
        >
          One of the most advanced Windows docks ever built.
        </motion.h1>

        <motion.p
          initial={prefersReduced ? false : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.4, delay: prefersReduced ? 0 : 0.08, ease: EASE_OUT_STRONG }}
          className="mx-auto mt-5 max-w-2xl text-pretty text-[15px] leading-relaxed text-[#9EA3B0] sm:text-[17px]"
        >
          <span className="font-medium text-[#E4E4E7]">{WINDOWS_RELEASE.sizeLabel} single Rust EXE</span>{' '}
          · Direct3D 11 HLSL Liquid Glass · 11-Module Dynamic Island · Zero Electron or .NET.
        </motion.p>

        {/* Actions + Copyable SHA-256 Pill */}
        <motion.div
          initial={prefersReduced ? false : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.4, delay: prefersReduced ? 0 : 0.12, ease: EASE_OUT_STRONG }}
          className="mt-7 flex flex-col items-center gap-3.5"
        >
          <div className="flex flex-wrap items-center justify-center gap-2.5">
            <a
              href={WINDOWS_RELEASE.downloadUrl}
              download={WINDOWS_RELEASE.fileName}
              className="inline-flex items-center gap-2 rounded-full bg-[#E4E4E7] px-5 py-2.5 text-sm font-semibold text-[#08090B] shadow-[0_12px_34px_rgba(228,228,231,0.14)] transition-[background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:bg-white motion-safe:active:scale-[0.97]"
            >
              <Download className="h-4 w-4 stroke-[2.3]" />
              <span>Download for Windows</span>
              <span className="font-mono-tabular text-xs font-medium text-[#08090B]/70">
                {WINDOWS_RELEASE.version} · {WINDOWS_RELEASE.sizeLabel}
              </span>
            </a>

            <a
              href={WINDOWS_RELEASE.repoUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-2 rounded-full border border-white/[0.12] bg-white/[0.03] px-4 py-2.5 text-sm font-medium text-[#E4E4E7] transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/25 hover:bg-white/[0.07] motion-safe:active:scale-[0.97]"
            >
              <Github className="h-4 w-4" />
              <span>GitHub (GPL-3.0)</span>
            </a>
          </div>

          <button
            type="button"
            onClick={handleCopySha}
            aria-label={copiedSha ? 'SHA-256 copied to clipboard' : 'Copy SHA-256 checksum'}
            title={`Copy full SHA-256: ${WINDOWS_RELEASE.sha256}`}
            className="font-mono-tabular inline-flex items-center gap-2 rounded-full border border-white/[0.08] bg-[#0E1015] px-3 py-1 text-[11px] text-[#9EA3B0] transition-[border-color,color,background-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] hover:border-white/20 hover:bg-[#14171E] hover:text-[#F4F4F5] motion-safe:active:scale-[0.97]"
          >
            <span className="text-[#717786]">SHA-256</span>
            <span className="text-[#D4D4D8]">{WINDOWS_RELEASE.sha256Short}</span>
            {copiedSha ? (
              <span className="inline-flex items-center gap-1 text-[#E4E4E7]">
                <Check className="h-3 w-3" />
                Copied
              </span>
            ) : (
              <Copy className="h-3 w-3 text-[#8F96A3]" />
            )}
          </button>
        </motion.div>
      </div>

      {/* Flagship Real v1.7.0 Product Stage (Strictly Real v1.7.0 Captures) */}
      <motion.div
        id="stage"
        initial={prefersReduced ? false : { opacity: 0, y: 14, scale: 0.985 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        transition={{ duration: 0.48, delay: prefersReduced ? 0 : 0.16, ease: EASE_OUT_STRONG }}
        className="studio-stage relative mt-12 overflow-hidden rounded-[22px] sm:mt-14 sm:rounded-[26px]"
      >
        {/* Stage Header Bar + Live v1.7.0 Capture Switcher */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.07] bg-white/[0.015] px-4 py-3 sm:px-6">
          <div className="flex items-center gap-2.5">
            <img
              src="/brand/logo.png"
              alt=""
              width={20}
              height={20}
              className="h-5 w-5 rounded-[5px]"
            />
            <span className="font-mono-tabular text-[11px] font-medium text-[#C4C7D0]">
              {activePreview.caption}
            </span>
          </div>

          <div
            role="group"
            aria-label="Hero v1.7.0 capture switcher"
            className="inline-flex flex-wrap items-center rounded-full border border-white/[0.09] bg-[#08090B]/85 p-0.5"
          >
            {HERO_PREVIEWS.map((item) => {
              const Icon = item.icon;
              const selected = item.id === activePreview.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setPreviewId(item.id)}
                  aria-pressed={selected}
                  className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[11px] font-medium transition-[background-color,color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] motion-safe:active:scale-[0.97] ${
                    selected
                      ? 'bg-[#E4E4E7] text-[#08090B]'
                      : 'text-[#9EA3B0] hover:text-[#F4F4F5]'
                  }`}
                >
                  <Icon className="h-3 w-3 shrink-0" />
                  <span>{item.label}</span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="relative flex flex-col items-center justify-between gap-8 px-4 py-8 sm:gap-10 sm:px-8 sm:py-10">
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-x-0 bottom-0 h-40 bg-gradient-to-t from-black/55 to-transparent"
          />

          {/* Top Layer: Real v1.7.0 Dynamic Island Capture (Home Hub / Codex 7D AI / System Stats) */}
          <div className="relative z-10 flex min-h-[260px] w-full items-center justify-center sm:min-h-[370px]">
            <AnimatePresence mode="wait">
              <motion.img
                key={activePreview.src}
                src={activePreview.src}
                alt={activePreview.alt}
                width={activePreview.width}
                height={activePreview.height}
                initial={prefersReduced ? false : { opacity: 0, scale: 0.98 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={prefersReduced ? { opacity: 0 } : { opacity: 0, scale: 0.98 }}
                transition={
                  prefersReduced ? REDUCED_INSTANT : { duration: 0.2, ease: EASE_OUT_STRONG }
                }
                className="max-h-[370px] w-auto max-w-full rounded-[18px] border border-white/[0.12] object-contain shadow-[0_28px_72px_rgba(0,0,0,0.78)]"
              />
            </AnimatePresence>
          </div>

          {/* Bottom Layer: Full-Width Real v1.7.0 Liquid Glass Dock Bar */}
          <div className="relative z-10 w-full">
            <div className="overflow-hidden rounded-[16px] border border-white/[0.11] bg-[#0A0C10]/90 shadow-[0_24px_64px_rgba(0,0,0,0.82)]">
              <img
                src="/screens/v170_dock_bar.png"
                alt="ChalzDock v1.7.0 Liquid Glass Dock Bar with Start, Spotlight, apps, Control Center, CPU/RAM/GPU telemetry, Clock, System Tray, Stacks, and Recycle Bin"
                width={1366}
                height={96}
                className="block h-auto w-full select-none"
              />
            </div>
          </div>
        </div>
      </motion.div>
    </section>
  );
}
