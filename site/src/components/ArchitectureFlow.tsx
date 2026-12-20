import { useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { ARCH_SCHEMATIC_NODES, type ArchNodeId } from '../data/dockData';
import {
  EASE_OUT_STRONG,
  REDUCED_INSTANT,
  SPRING_MASCOT,
  SPRING_NODE,
} from '../lib/motionTokens';
import { BorderBeam } from './MotionPrimitives';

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

const WATCHDOG_PATH = 'M 164 142 C 204 142, 206 52, 248 52 L 540 52';
const MAIN_PIPELINE_PATH = 'M 164 153 L 684 153';
const WORKER_PATHS = [
  { id: 'worker-stats', d: 'M 299 256 L 299 182', pulseClass: 'arch-pulse-worker-stats' },
  {
    id: 'worker-conv',
    d: 'M 461 256 C 461 215, 515 215, 515 182',
    pulseClass: 'arch-pulse-worker-conv',
  },
  {
    id: 'worker-mon',
    d: 'M 623 256 C 623 215, 565 215, 565 182',
    pulseClass: 'arch-pulse-worker-mon',
  },
  {
    id: 'worker-media',
    d: 'M 788 256 C 788 215, 773 215, 773 182',
    pulseClass: 'arch-pulse-worker-media',
  },
] as const;

// Non-uniform wave delays capped under 240ms
const NODE_DELAYS = [0, 0.035, 0.068, 0.098, 0.125, 0.15, 0.172, 0.192, 0.21, 0.226] as const;

export function ArchitectureFlow() {
  const [selectedWinId, setSelectedWinId] = useState<ArchNodeId>('dcomp');
  const reduceMotion = useReducedMotion() ?? false;
  const schematicRef = useRef<HTMLDivElement | null>(null);
  const schematicInView = useInView(schematicRef, { once: true, amount: 0.2 });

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

        {/* Desktop Visual Packet Schematic with Composite-Only Platinum Signal Pulses */}
        <div
          ref={schematicRef}
          className="studio-stage relative hidden w-full overflow-hidden rounded-[20px] px-4 py-5 md:block"
        >
          <BorderBeam duration={9.5} />

          <svg viewBox="0 0 880 326" className="relative z-10 h-auto w-full select-none" aria-hidden="true">
            <defs>
              <linearGradient
                id="platinum-pulse-trail"
                gradientUnits="userSpaceOnUse"
                x1="-34"
                y1="0"
                x2="4"
                y2="0"
              >
                <stop offset="0%" stopColor="rgba(228,228,231,0)" />
                <stop offset="72%" stopColor="rgba(228,228,231,0.58)" />
                <stop offset="100%" stopColor="rgba(244,244,245,0.96)" />
              </linearGradient>
              <linearGradient
                id="platinum-pulse-vertical"
                gradientUnits="userSpaceOnUse"
                x1="0"
                y1="20"
                x2="0"
                y2="-3"
              >
                <stop offset="0%" stopColor="rgba(228,228,231,0)" />
                <stop offset="75%" stopColor="rgba(228,228,231,0.52)" />
                <stop offset="100%" stopColor="rgba(244,244,245,0.9)" />
              </linearGradient>
            </defs>

            {/* Static base conduits */}
            <path
              d={WATCHDOG_PATH}
              fill="none"
              stroke="rgba(255,255,255,0.14)"
              strokeWidth="1.5"
              strokeDasharray="4 4"
            />
            <path
              d={MAIN_PIPELINE_PATH}
              fill="none"
              stroke="rgba(255,255,255,0.18)"
              strokeWidth="1.75"
            />
            {WORKER_PATHS.map((wp) => (
              <path
                key={wp.id}
                d={wp.d}
                fill="none"
                stroke="rgba(255,255,255,0.12)"
                strokeWidth="1.25"
              />
            ))}

            {/* Composite-only transform + opacity platinum signal pulses */}
            {!reduceMotion && (
              <>
                <g className="arch-pulse-main">
                  <rect x="-34" y="-1.5" width="38" height="3" rx="1.5" fill="url(#platinum-pulse-trail)" />
                  <circle cx="0" cy="0" r="5" fill="rgba(228,228,231,0.22)" />
                  <circle cx="0" cy="0" r="2.2" fill="#F4F4F5" />
                </g>

                <g className="arch-pulse-watchdog">
                  <circle cx="0" cy="0" r="4.5" fill="rgba(228,228,231,0.2)" />
                  <circle cx="0" cy="0" r="2" fill="#E4E4E7" />
                </g>

                {WORKER_PATHS.map((wp) => (
                  <g key={`${wp.id}-pulse`} className={wp.pulseClass}>
                    <rect
                      x="-1.25"
                      y="-3"
                      width="2.5"
                      height="23"
                      rx="1.25"
                      fill="url(#platinum-pulse-vertical)"
                    />
                    <circle cx="0" cy="0" r="4" fill="rgba(228,228,231,0.18)" />
                    <circle cx="0" cy="0" r="1.8" fill="#E4E4E7" />
                  </g>
                ))}
              </>
            )}

            {WIN_SVG_NODES.map((placement, idx) => {
              const meta = ARCH_SCHEMATIC_NODES.find((n) => n.id === placement.id)!;
              const isSelected = selectedWinId === placement.id;

              return (
                <motion.g
                  key={placement.id}
                  onClick={() => setSelectedWinId(placement.id)}
                  initial={reduceMotion ? false : { opacity: 0, y: 8 }}
                  animate={schematicInView || reduceMotion ? { opacity: 1, y: 0 } : { opacity: 0, y: 8 }}
                  transition={
                    reduceMotion
                      ? REDUCED_INSTANT
                      : {
                          duration: 0.38,
                          delay: NODE_DELAYS[idx] ?? 0.22,
                          ease: EASE_OUT_STRONG,
                        }
                  }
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
                </motion.g>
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
          {ARCH_SCHEMATIC_NODES.map((node, idx) => {
            const isSelected = selectedWinId === node.id;
            return (
              <motion.button
                key={node.id}
                type="button"
                aria-pressed={isSelected}
                onClick={() => setSelectedWinId(node.id)}
                initial={reduceMotion ? false : { opacity: 0, y: 8 }}
                whileInView={{ opacity: 1, y: 0 }}
                viewport={{ once: true, amount: 0.2 }}
                transition={
                  reduceMotion
                    ? REDUCED_INSTANT
                    : {
                        duration: 0.36,
                        delay: NODE_DELAYS[idx] ?? 0.22,
                        ease: EASE_OUT_STRONG,
                      }
                }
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
              </motion.button>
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
