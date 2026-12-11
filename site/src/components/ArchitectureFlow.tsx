import { useState } from 'react';
import { motion, useReducedMotion } from 'motion/react';
import {
  ARCH_SCHEMATIC_NODES,
  LINUX_ARCH_NODES,
  type ArchNodeId,
  type LinuxArchNodeId,
  type PlatformId,
} from '../data/dockData';
import { REDUCED_INSTANT, SPRING_MASCOT, SPRING_NODE } from '../lib/motionTokens';

interface SvgNodePlacement<T extends string> {
  id: T;
  x: number;
  y: number;
  w: number;
  h: number;
  sub: string;
}

const WIN_SVG_NODES: SvgNodePlacement<ArchNodeId>[] = [
  { id: 'root', x: 18, y: 120, w: 146, h: 64, sub: '2.90 MiB Single EXE' },
  { id: 'watchdog', x: 250, y: 24, w: 196, h: 56, sub: 'WaitForSingleObject(INFINITE)' },
  { id: 'taskbar', x: 540, y: 24, w: 186, h: 56, sub: 'Shell_TrayWnd Restored' },
  { id: 'loop', x: 230, y: 124, w: 174, h: 58, sub: '150ms ↔ DwmFlush' },
  { id: 'dcomp', x: 458, y: 124, w: 174, h: 58, sub: 'HLSL Liquid Glass' },
  { id: 'reap', x: 686, y: 124, w: 174, h: 58, sub: '10s threshold (2s poll)' },
  { id: 'gsmtc', x: 230, y: 256, w: 140, h: 50, sub: 'Playing Priority' },
  { id: 'wasapi', x: 392, y: 256, w: 140, h: 50, sub: 'Audio Endpoints' },
  { id: 'shelf', x: 554, y: 256, w: 140, h: 50, sub: 'Snip & Color Picker' },
  { id: 'storage', x: 716, y: 256, w: 144, h: 50, sub: 'Allowlisted Scan' },
];

const LINUX_SVG_NODES: SvgNodePlacement<LinuxArchNodeId>[] = [
  { id: 'main', x: 18, y: 120, w: 154, h: 64, sub: '313 KB Tarball' },
  { id: 'config', x: 250, y: 24, w: 206, h: 56, sub: '~/.config/chalzdock' },
  { id: 'ci', x: 530, y: 24, w: 230, h: 56, sub: 'repository_dispatch' },
  { id: 'physics', x: 226, y: 124, w: 182, h: 58, sub: 'Spring & Cosine' },
  { id: 'ui', x: 456, y: 124, w: 196, h: 58, sub: 'wlr-layer-shell' },
  { id: 'desktop', x: 698, y: 124, w: 164, h: 58, sub: 'XDG App Scan' },
  { id: 'media', x: 226, y: 256, w: 190, h: 50, sub: 'playerctl / D-Bus' },
  { id: 'audio', x: 444, y: 256, w: 196, h: 50, sub: 'wpctl / pactl' },
  { id: 'system', x: 668, y: 256, w: 194, h: 50, sub: '/proc & /sys' },
];

interface ArchitectureFlowProps {
  platform: PlatformId;
  onPlatformChange: (platform: PlatformId) => void;
}

export function ArchitectureFlow({ platform, onPlatformChange }: ArchitectureFlowProps) {
  const [selectedWinId, setSelectedWinId] = useState<ArchNodeId>('dcomp');
  const [selectedLinuxId, setSelectedLinuxId] = useState<LinuxArchNodeId>('ui');
  const reduceMotion = useReducedMotion() ?? false;

  const isWindows = platform === 'windows';

  const selectedWinNode =
    ARCH_SCHEMATIC_NODES.find((node) => node.id === selectedWinId) ?? ARCH_SCHEMATIC_NODES[0];
  const selectedLinuxNode =
    LINUX_ARCH_NODES.find((node) => node.id === selectedLinuxId) ?? LINUX_ARCH_NODES[0];

  const activeNode = isWindows ? selectedWinNode : selectedLinuxNode;

  return (
    <section id="architecture" className="border-t border-white/[0.07] py-20 sm:py-24">
      <div className="mx-auto max-w-5xl px-4">
        {/* Header + Platform Switcher */}
        <div className="mb-10 flex flex-col items-start justify-between gap-5 md:flex-row md:items-end">
          <div className="flex items-center gap-4">
            <motion.img
              src="/brand/settings.png"
              alt="ChalzDock Architecture Mascot"
              width={48}
              height={48}
              whileHover={reduceMotion ? undefined : { rotate: -6, scale: 1.05 }}
              transition={SPRING_MASCOT}
              className="h-12 w-12 shrink-0 rounded-[13px] shadow-[0_10px_28px_rgba(0,0,0,0.6)]"
            />
            <div>
              <h2 className="text-2xl font-bold tracking-[-0.03em] text-zinc-100 sm:text-4xl">
                {isWindows ? 'Direct to the Windows GPU.' : 'Native to the Wayland compositor.'}
              </h2>
              <p className="mt-1.5 text-sm text-zinc-400">
                {isWindows
                  ? 'Single-EXE Win32 & D3D11 HLSL process tree. Select any node to inspect its Rust module.'
                  : 'GTK4 & gtk4-layer-shell architecture sharing config and spring physics with Windows.'}
              </p>
            </div>
          </div>

          <div
            role="group"
            aria-label="Architecture platform"
            className="inline-flex max-w-full flex-wrap shrink-0 rounded-full border border-white/10 bg-[#101216] p-1"
          >
            {([
              { id: 'windows', label: 'Windows · D3D11' },
              { id: 'linux', label: 'Linux · GTK4' },
            ] as const).map((tab) => {
              const active = platform === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  aria-pressed={active}
                  onClick={() => onPlatformChange(tab.id)}
                  className={`relative rounded-full px-3.5 py-1.5 text-xs font-medium transition-colors duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] ${
                    active ? 'text-[#08090B]' : 'text-zinc-400 hover:text-zinc-100'
                  }`}
                >
                  {active && (
                    <motion.span
                      layoutId="arch-platform-pill"
                      transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                      aria-hidden="true"
                      className="absolute inset-0 rounded-full bg-[#E4E4E7]"
                    />
                  )}
                  <span className="relative z-10 whitespace-nowrap">{tab.label}</span>
                </button>
              );
            })}
          </div>
        </div>

        {/* Desktop Visual Packet Schematic (Strictly Visual; Interactive Controls Below) */}
        <div className="hidden w-full overflow-hidden py-2 md:block">
          {isWindows ? (
            <svg viewBox="0 0 880 326" className="h-auto w-full select-none" aria-hidden="true">
              <defs>
                <filter id="platinum-glow-win" x="-40%" y="-40%" width="180%" height="180%">
                  <feGaussianBlur stdDeviation="3" result="blur" />
                  <feMerge>
                    <feMergeNode in="blur" />
                    <feMergeNode in="SourceGraphic" />
                  </feMerge>
                </filter>
              </defs>

              <path
                d="M 164 142 C 204 142, 206 52, 250 52 L 540 52"
                fill="none"
                stroke="rgba(255,255,255,0.14)"
                strokeWidth="1.5"
                strokeDasharray="4 4"
              />
              <path
                d="M 164 153 L 686 153"
                fill="none"
                stroke="rgba(255,255,255,0.18)"
                strokeWidth="1.75"
              />
              <path d="M 300 256 L 300 182" fill="none" stroke="rgba(255,255,255,0.11)" strokeWidth="1.25" />
              <path
                d="M 462 256 C 462 215, 515 215, 515 182"
                fill="none"
                stroke="rgba(255,255,255,0.11)"
                strokeWidth="1.25"
              />
              <path
                d="M 624 256 C 624 215, 565 215, 565 182"
                fill="none"
                stroke="rgba(255,255,255,0.11)"
                strokeWidth="1.25"
              />
              <path
                d="M 788 256 C 788 215, 773 215, 773 182"
                fill="none"
                stroke="rgba(255,255,255,0.11)"
                strokeWidth="1.25"
              />

              {!reduceMotion && (
                <>
                  <motion.circle
                    r="3.2"
                    fill="#E4E4E7"
                    filter="url(#platinum-glow-win)"
                    animate={{ cx: [164, 404, 632, 686] }}
                    transition={{ duration: 2.0, repeat: Infinity, ease: 'linear' }}
                    cy={153}
                  />
                  <motion.circle
                    r="2.4"
                    fill="#A1A5B2"
                    animate={{ cy: [256, 184], opacity: [0.2, 0.9, 0.2] }}
                    transition={{ duration: 1.8, repeat: Infinity, ease: 'linear' }}
                    cx={300}
                  />
                </>
              )}

              {WIN_SVG_NODES.map((placement) => {
                const meta = ARCH_SCHEMATIC_NODES.find((n) => n.id === placement.id)!;
                const isSelected = selectedWinId === placement.id;

                return (
                  <g
                    key={placement.id}
                    onClick={() => setSelectedWinId(placement.id)}
                    className="cursor-pointer"
                  >
                    <rect
                      x={placement.x}
                      y={placement.y}
                      width={placement.w}
                      height={placement.h}
                      rx={12}
                      fill={isSelected ? '#161920' : '#0D0F13'}
                      stroke={isSelected ? 'rgba(228, 228, 231, 0.65)' : 'rgba(255, 255, 255, 0.1)'}
                      strokeWidth={isSelected ? 1.5 : 1}
                    />
                    {isSelected && (
                      <motion.rect
                        layoutId="arch-active-ring-win"
                        x={placement.x - 3}
                        y={placement.y - 3}
                        width={placement.w + 6}
                        height={placement.h + 6}
                        rx={14}
                        fill="none"
                        stroke="rgba(228, 228, 231, 0.35)"
                        strokeWidth="1.25"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                      />
                    )}
                    <text
                      x={placement.x + 12}
                      y={placement.y + 22}
                      fill={isSelected ? '#F4F4F5' : '#D4D4D8'}
                      fontSize="12.5"
                      fontWeight="600"
                      fontFamily="Geist, system-ui, sans-serif"
                    >
                      {meta.shortLabel}
                    </text>
                    <text
                      x={placement.x + 12}
                      y={placement.y + 40}
                      fill="#8F96A3"
                      fontSize="10.5"
                      fontFamily="JetBrains Mono, ui-monospace, monospace"
                    >
                      {placement.sub}
                    </text>
                  </g>
                );
              })}
            </svg>
          ) : (
            <svg viewBox="0 0 880 326" className="h-auto w-full select-none" aria-hidden="true">
              <defs>
                <filter id="platinum-glow-linux" x="-40%" y="-40%" width="180%" height="180%">
                  <feGaussianBlur stdDeviation="3" result="blur" />
                  <feMerge>
                    <feMergeNode in="blur" />
                    <feMergeNode in="SourceGraphic" />
                  </feMerge>
                </filter>
              </defs>

              {/* Config & CI Sync Path */}
              <path
                d="M 172 142 C 210 142, 212 52, 250 52 L 530 52"
                fill="none"
                stroke="rgba(255,255,255,0.14)"
                strokeWidth="1.5"
                strokeDasharray="4 4"
              />

              {/* Main Wayland Render Spine: main -> physics -> ui -> desktop */}
              <path
                d="M 172 153 L 698 153"
                fill="none"
                stroke="rgba(255,255,255,0.18)"
                strokeWidth="1.75"
              />

              {/* System Adapter Feeders into GTK4 UI */}
              <path
                d="M 321 256 C 321 215, 510 215, 510 182"
                fill="none"
                stroke="rgba(255,255,255,0.11)"
                strokeWidth="1.25"
              />
              <path
                d="M 542 256 L 542 182"
                fill="none"
                stroke="rgba(255,255,255,0.11)"
                strokeWidth="1.25"
              />
              <path
                d="M 765 256 C 765 215, 595 215, 595 182"
                fill="none"
                stroke="rgba(255,255,255,0.11)"
                strokeWidth="1.25"
              />

              {!reduceMotion && (
                <>
                  <motion.circle
                    r="3.2"
                    fill="#E4E4E7"
                    filter="url(#platinum-glow-linux)"
                    animate={{ cx: [172, 408, 652, 698] }}
                    transition={{ duration: 2.0, repeat: Infinity, ease: 'linear' }}
                    cy={153}
                  />
                  <motion.circle
                    r="2.4"
                    fill="#A1A5B2"
                    animate={{ cy: [256, 184], opacity: [0.2, 0.9, 0.2] }}
                    transition={{ duration: 1.8, repeat: Infinity, ease: 'linear' }}
                    cx={542}
                  />
                </>
              )}

              {LINUX_SVG_NODES.map((placement) => {
                const meta = LINUX_ARCH_NODES.find((n) => n.id === placement.id)!;
                const isSelected = selectedLinuxId === placement.id;

                return (
                  <g
                    key={placement.id}
                    onClick={() => setSelectedLinuxId(placement.id)}
                    className="cursor-pointer"
                  >
                    <rect
                      x={placement.x}
                      y={placement.y}
                      width={placement.w}
                      height={placement.h}
                      rx={12}
                      fill={isSelected ? '#161920' : '#0D0F13'}
                      stroke={isSelected ? 'rgba(228, 228, 231, 0.65)' : 'rgba(255, 255, 255, 0.1)'}
                      strokeWidth={isSelected ? 1.5 : 1}
                    />
                    {isSelected && (
                      <motion.rect
                        layoutId="arch-active-ring-linux"
                        x={placement.x - 3}
                        y={placement.y - 3}
                        width={placement.w + 6}
                        height={placement.h + 6}
                        rx={14}
                        fill="none"
                        stroke="rgba(228, 228, 231, 0.35)"
                        strokeWidth="1.25"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                      />
                    )}
                    <text
                      x={placement.x + 12}
                      y={placement.y + 22}
                      fill={isSelected ? '#F4F4F5' : '#D4D4D8'}
                      fontSize="12.5"
                      fontWeight="600"
                      fontFamily="Geist, system-ui, sans-serif"
                    >
                      {meta.shortLabel}
                    </text>
                    <text
                      x={placement.x + 12}
                      y={placement.y + 40}
                      fill="#8F96A3"
                      fontSize="10.5"
                      fontFamily="JetBrains Mono, ui-monospace, monospace"
                    >
                      {placement.sub}
                    </text>
                  </g>
                );
              })}
            </svg>
          )}
        </div>

        {/* Accessible Semantic HTML Node Cards (Mobile & Desktop) */}
        <div
          role="group"
          aria-label={isWindows ? 'Windows architecture modules' : 'Linux architecture modules'}
          className="mt-3 grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-4"
        >
          {isWindows
            ? ARCH_SCHEMATIC_NODES.map((node) => {
                const isSelected = selectedWinId === node.id;
                return (
                  <button
                    key={node.id}
                    type="button"
                    aria-pressed={isSelected}
                    onClick={() => setSelectedWinId(node.id)}
                    className={`relative flex flex-col items-start rounded-xl border p-3.5 text-left transition-[background-color,border-color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#E4E4E7] ${
                      isSelected
                        ? 'border-[#E4E4E7]/50 bg-[#161920]'
                        : 'border-white/10 bg-[#0D0F13] hover:border-white/20 hover:bg-[#12151B]'
                    }`}
                  >
                    {isSelected && (
                      <motion.span
                        layoutId="arch-card-active-win"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                        aria-hidden="true"
                        className="pointer-events-none absolute -inset-px rounded-xl border border-[#E4E4E7]/55"
                      />
                    )}
                    <span className="relative z-10 text-[13px] font-semibold leading-snug text-zinc-100">
                      {node.shortLabel}
                    </span>
                    <span className="font-mono-tabular relative z-10 mt-1 text-[13px] leading-snug text-zinc-400">
                      {node.badge}
                    </span>
                  </button>
                );
              })
            : LINUX_ARCH_NODES.map((node) => {
                const isSelected = selectedLinuxId === node.id;
                return (
                  <button
                    key={node.id}
                    type="button"
                    aria-pressed={isSelected}
                    onClick={() => setSelectedLinuxId(node.id)}
                    className={`relative flex flex-col items-start rounded-xl border p-3.5 text-left transition-[background-color,border-color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#E4E4E7] ${
                      isSelected
                        ? 'border-[#E4E4E7]/50 bg-[#161920]'
                        : 'border-white/10 bg-[#0D0F13] hover:border-white/20 hover:bg-[#12151B]'
                    }`}
                  >
                    {isSelected && (
                      <motion.span
                        layoutId="arch-card-active-linux"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                        aria-hidden="true"
                        className="pointer-events-none absolute -inset-px rounded-xl border border-[#E4E4E7]/55"
                      />
                    )}
                    <span className="relative z-10 text-[13px] font-semibold leading-snug text-zinc-100">
                      {node.shortLabel}
                    </span>
                    <span className="font-mono-tabular relative z-10 mt-1 text-[13px] leading-snug text-zinc-400">
                      {node.badge}
                    </span>
                  </button>
                );
              })}
        </div>

        {/* Selected Module Inspection Strip */}
        <div className="mt-4 flex flex-col justify-between gap-4 border-t border-white/[0.07] pt-5 sm:flex-row sm:items-center">
          <div className="flex items-center gap-3.5">
            <img
              src={activeNode.mascotSrc}
              alt=""
              width={40}
              height={40}
              className="h-10 w-10 shrink-0 rounded-[11px] border border-white/10"
            />
            <div>
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-sm font-semibold text-zinc-100">{activeNode.title}</span>
                <code className="font-mono-tabular rounded bg-white/[0.06] px-2 py-0.5 text-[11px] text-zinc-200">
                  {activeNode.file}
                </code>
                <span className="font-mono-tabular text-[11px] text-zinc-400">
                  {activeNode.badge}
                </span>
              </div>
              <p className="mt-1 text-xs leading-relaxed text-zinc-400">{activeNode.role}</p>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
