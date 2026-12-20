import { useState } from 'react';
import { motion, useReducedMotion } from 'motion/react';
import { ARCH_SCHEMATIC_NODES, type ArchNodeId } from '../data/dockData';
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
  { id: 'root', x: 18, y: 120, w: 146, h: 64, sub: '3.75 MiB Single EXE' },
  { id: 'watchdog', x: 248, y: 24, w: 196, h: 56, sub: 'WaitForSingleObject(INFINITE)' },
  { id: 'taskbar', x: 540, y: 24, w: 196, h: 56, sub: 'Explorer & Game Guard' },
  { id: 'loop', x: 228, y: 124, w: 176, h: 58, sub: 'VSync · 55ms · 150ms' },
  { id: 'dcomp', x: 456, y: 124, w: 176, h: 58, sub: 'HLSL .cso + DComp' },
  { id: 'reap', x: 684, y: 124, w: 178, h: 58, sub: '10s Reap + DXGI Trim' },
  { id: 'stats', x: 228, y: 256, w: 142, h: 50, sub: 'Off-Thread Pollers' },
  { id: 'converter', x: 390, y: 256, w: 142, h: 50, sub: 'Dynamic PDF + AI' },
  { id: 'monitors', x: 552, y: 256, w: 142, h: 50, sub: 'DDC/CI + Follow DPI' },
  { id: 'media', x: 714, y: 256, w: 148, h: 50, sub: 'GSMTC · Clipboard' },
];

export function ArchitectureFlow() {
  const [selectedWinId, setSelectedWinId] = useState<ArchNodeId>('dcomp');
  const reduceMotion = useReducedMotion() ?? false;

  const activeNode =
    ARCH_SCHEMATIC_NODES.find((node) => node.id === selectedWinId) ?? ARCH_SCHEMATIC_NODES[0];

  return (
    <section id="architecture" className="scroll-mt-16 border-t border-white/[0.08] py-20 sm:py-24">
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        {/* Header */}
        <div className="mb-10 flex items-start gap-4">
          <motion.img
            src="/brand/settings.png"
            alt="ChalzDock Engine Architecture emblem"
            width={48}
            height={48}
            whileHover={reduceMotion ? undefined : { rotate: -6, scale: 1.05 }}
            transition={SPRING_MASCOT}
            className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[0_12px_30px_rgba(0,0,0,0.62)]"
          />
          <div>
            <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[#9EA3B0]">
              Process &amp; Worker Topology
            </p>
            <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[#F4F4F5] sm:text-4xl">
              Direct to the Windows GPU.
            </h2>
            <p className="mt-1.5 text-sm text-[#9EA3B0]">
              Single-EXE Win32, Direct3D 11 HLSL, Direct2D, and DirectComposition process tree. Select any node to inspect its Rust module.
            </p>
          </div>
        </div>

        {/* Desktop Visual Packet Schematic */}
        <div className="studio-stage hidden w-full overflow-hidden rounded-[20px] px-4 py-5 md:block">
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
              d="M 164 142 C 204 142, 206 52, 248 52 L 540 52"
              fill="none"
              stroke="rgba(255,255,255,0.14)"
              strokeWidth="1.5"
              strokeDasharray="4 4"
            />
            <path
              d="M 164 153 L 684 153"
              fill="none"
              stroke="rgba(255,255,255,0.2)"
              strokeWidth="1.75"
            />
            <path d="M 299 256 L 299 182" fill="none" stroke="rgba(255,255,255,0.12)" strokeWidth="1.25" />
            <path
              d="M 461 256 C 461 215, 515 215, 515 182"
              fill="none"
              stroke="rgba(255,255,255,0.12)"
              strokeWidth="1.25"
            />
            <path
              d="M 623 256 C 623 215, 565 215, 565 182"
              fill="none"
              stroke="rgba(255,255,255,0.12)"
              strokeWidth="1.25"
            />
            <path
              d="M 788 256 C 788 215, 773 215, 773 182"
              fill="none"
              stroke="rgba(255,255,255,0.12)"
              strokeWidth="1.25"
            />

            {!reduceMotion && (
              <>
                <motion.circle
                  r="3.2"
                  fill="#E4E4E7"
                  filter="url(#platinum-glow-win)"
                  animate={{ cx: [164, 404, 632, 684] }}
                  transition={{ duration: 2.0, repeat: Infinity, ease: 'linear' }}
                  cy={153}
                />
                <motion.circle
                  r="2.4"
                  fill="#A1A5B2"
                  animate={{ cy: [256, 184], opacity: [0.2, 0.9, 0.2] }}
                  transition={{ duration: 1.8, repeat: Infinity, ease: 'linear' }}
                  cx={299}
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
                    fill={isSelected ? '#171B24' : '#0D0F14'}
                    stroke={isSelected ? 'rgba(228, 228, 231, 0.7)' : 'rgba(255, 255, 255, 0.1)'}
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
                    fontSize="10.2"
                    fontFamily="JetBrains Mono, ui-monospace, monospace"
                  >
                    {placement.sub}
                  </text>
                </g>
              );
            })}
          </svg>
        </div>

        {/* Accessible Semantic HTML Node Selector Grid */}
        <div
          role="group"
          aria-label="Windows architecture modules"
          className="mt-4 grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-5"
        >
          {ARCH_SCHEMATIC_NODES.map((node) => {
            const isSelected = selectedWinId === node.id;
            return (
              <button
                key={node.id}
                type="button"
                aria-pressed={isSelected}
                onClick={() => setSelectedWinId(node.id)}
                className={`relative flex flex-col items-start rounded-xl border p-3.5 text-left transition-[background-color,border-color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] motion-safe:active:scale-[0.98] ${
                  isSelected
                    ? 'border-[#E4E4E7]/55 bg-[#151821]'
                    : 'border-white/[0.08] bg-[#0D0F14] hover:border-white/20 hover:bg-[#12151C]'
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
                <span className="relative z-10 text-[13px] font-semibold leading-snug text-[#F4F4F5]">
                  {node.shortLabel}
                </span>
                <span className="font-mono-tabular relative z-10 mt-1 text-[11px] leading-snug text-[#9EA3B0]">
                  {node.badge}
                </span>
              </button>
            );
          })}
        </div>

        {/* Selected Module Inspection Strip */}
        <div className="mt-5 flex flex-col justify-between gap-4 border-t border-white/[0.08] pt-5 sm:flex-row sm:items-center">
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
                <span className="text-sm font-semibold text-[#F4F4F5]">{activeNode.title}</span>
                <code className="font-mono-tabular rounded bg-white/[0.06] px-2 py-0.5 text-[11px] text-[#E4E4E7]">
                  {activeNode.file}
                </code>
                <span className="font-mono-tabular text-[11px] text-[#9EA3B0]">
                  {activeNode.badge}
                </span>
              </div>
              <p className="mt-1 text-xs leading-relaxed text-[#9EA3B0]">{activeNode.role}</p>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
