import { useRef, useState, type CSSProperties } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { ARCH_SCHEMATIC_NODES, WINDOWS_RELEASE, type ArchNodeId } from '../data/dockData';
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
  { id: 'root', x: 18, y: 120, w: 146, h: 64, sub: `${WINDOWS_RELEASE.sizeLabel} Single EXE` },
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

interface CircuitConduit {
  id: string;
  from: ArchNodeId;
  to: ArchNodeId;
  d: string;
  ports: [[number, number], [number, number]];
  dashed?: boolean;
  mainBus?: boolean;
}

const CIRCUIT_CONDUITS: CircuitConduit[] = [
  {
    id: 'root-watchdog',
    from: 'root',
    to: 'watchdog',
    d: 'M 164 140 L 194 140 Q 204 140 204 130 L 204 62 Q 204 52 214 52 L 248 52',
    ports: [
      [164, 140],
      [248, 52],
    ],
    dashed: true,
  },
  {
    id: 'watchdog-taskbar',
    from: 'watchdog',
    to: 'taskbar',
    d: 'M 444 52 L 540 52',
    ports: [
      [444, 52],
      [540, 52],
    ],
    dashed: true,
  },
  {
    id: 'root-loop',
    from: 'root',
    to: 'loop',
    d: 'M 164 153 L 228 153',
    ports: [
      [164, 153],
      [228, 153],
    ],
    mainBus: true,
  },
  {
    id: 'loop-dcomp',
    from: 'loop',
    to: 'dcomp',
    d: 'M 404 153 L 456 153',
    ports: [
      [404, 153],
      [456, 153],
    ],
    mainBus: true,
  },
  {
    id: 'dcomp-reap',
    from: 'dcomp',
    to: 'reap',
    d: 'M 632 153 L 684 153',
    ports: [
      [632, 153],
      [684, 153],
    ],
    mainBus: true,
  },
  {
    id: 'stats-loop',
    from: 'stats',
    to: 'loop',
    d: 'M 299 256 L 299 182',
    ports: [
      [299, 256],
      [299, 182],
    ],
  },
  {
    id: 'converter-dcomp',
    from: 'converter',
    to: 'dcomp',
    d: 'M 461 256 L 461 227 Q 461 219 469 219 L 506 219 Q 514 219 514 211 L 514 182',
    ports: [
      [461, 256],
      [514, 182],
    ],
  },
  {
    id: 'monitors-dcomp',
    from: 'monitors',
    to: 'dcomp',
    d: 'M 623 256 L 623 227 Q 623 219 615 219 L 582 219 Q 574 219 574 211 L 574 182',
    ports: [
      [623, 256],
      [574, 182],
    ],
  },
  {
    id: 'media-reap',
    from: 'media',
    to: 'reap',
    d: 'M 788 256 L 788 182',
    ports: [
      [788, 256],
      [788, 182],
    ],
  },
];

const CIRCUIT_STREAKS = [
  {
    id: 'streak-main-bus',
    d: 'M 164 153 L 684 153',
    dur: '2.8s',
    delay: '0s',
  },
  {
    id: 'streak-watchdog-bus',
    d: 'M 164 140 L 194 140 Q 204 140 204 130 L 204 62 Q 204 52 214 52 L 540 52',
    dur: '4.2s',
    delay: '1.1s',
  },
  {
    id: 'streak-worker-stats',
    d: 'M 299 256 L 299 182',
    dur: '2.6s',
    delay: '0s',
  },
  {
    id: 'streak-worker-converter',
    d: 'M 461 256 L 461 227 Q 461 219 469 219 L 506 219 Q 514 219 514 211 L 514 182',
    dur: '3.2s',
    delay: '0.9s',
  },
  {
    id: 'streak-worker-monitors',
    d: 'M 623 256 L 623 227 Q 623 219 615 219 L 582 219 Q 574 219 574 211 L 574 182',
    dur: '3.4s',
    delay: '1.7s',
  },
  {
    id: 'streak-worker-media',
    d: 'M 788 256 L 788 182',
    dur: '2.9s',
    delay: '2.4s',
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

  const isConduitActive = (conduit: CircuitConduit) =>
    selectedWinId === conduit.from ||
    selectedWinId === conduit.to ||
    (selectedWinId === 'root' && Boolean(conduit.mainBus));

  return (
    <section id="architecture" className="scroll-mt-16 border-t border-[var(--rim-hairline)] py-20 sm:py-24">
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
            className="mt-0.5 h-12 w-12 shrink-0 rounded-[13px] shadow-[var(--shadow-emblem)]"
          />
          <div>
            <p className="font-mono-tabular text-[11px] font-medium uppercase tracking-[0.14em] text-[var(--ink-muted)]">
              Process &amp; Worker Topology
            </p>
            <h2 className="mt-1.5 text-2xl font-bold tracking-[-0.03em] text-[var(--ink-primary)] sm:text-4xl">
              Direct to the Windows GPU.
            </h2>
            <p className="mt-1.5 text-sm text-[var(--ink-muted)]">
              Select any node to inspect its Rust module.
            </p>
          </div>
        </div>

        {/* Desktop Visual Packet Schematic with Rounded-Elbow Circuit Traces & Exact offset-path Streaks */}
        <div
          ref={schematicRef}
          className="studio-stage relative hidden w-full overflow-hidden rounded-[20px] px-4 py-5 md:block"
        >
          <BorderBeam duration={9.5} />

          <svg viewBox="0 0 880 326" className="relative z-10 h-auto w-full select-none" aria-hidden="true">
            <defs>
              <linearGradient
                id="circuit-streak-grad"
                gradientUnits="userSpaceOnUse"
                x1="-16"
                y1="0"
                x2="2"
                y2="0"
              >
                <stop offset="0%" style={{ stopColor: 'var(--svg-streak-0)' }} />
                <stop offset="70%" style={{ stopColor: 'var(--svg-streak-70)' }} />
                <stop offset="100%" style={{ stopColor: 'var(--svg-streak-100)' }} />
              </linearGradient>
            </defs>

            {/* Rounded-elbow circuit conduits with active endpoint lighting */}
            {CIRCUIT_CONDUITS.map((conduit) => {
              const active = isConduitActive(conduit);
              return (
                <path
                  key={conduit.id}
                  d={conduit.d}
                  fill="none"
                  stroke={active ? 'var(--svg-conduit-active)' : 'var(--svg-conduit)'}
                  strokeWidth={active ? 1.6 : conduit.mainBus ? 1.4 : 1.25}
                  strokeDasharray={conduit.dashed && !active ? '4 4' : undefined}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  className="transition-[stroke] duration-200"
                />
              );
            })}

            {/* Exact-path GPU offset-path hairline streaks (rendered behind nodes) */}
            {!reduceMotion &&
              CIRCUIT_STREAKS.map((streak) => (
                <g
                  key={streak.id}
                  className="circuit-streak"
                  style={
                    {
                      offsetPath: `path("${streak.d}")`,
                      ['--streak-dur' as string]: streak.dur,
                      ['--streak-delay' as string]: streak.delay,
                    } as CSSProperties
                  }
                >
                  <rect
                    x="-16"
                    y="-0.85"
                    width="18"
                    height="1.7"
                    rx="0.85"
                    fill="url(#circuit-streak-grad)"
                  />
                </g>
              ))}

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
                    fill={isSelected ? 'var(--svg-node-fill-active)' : 'var(--svg-node-fill)'}
                    stroke={isSelected ? 'var(--svg-node-stroke-active)' : 'var(--svg-node-stroke)'}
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
                      stroke="var(--svg-ring-active)"
                      strokeWidth="1.25"
                      transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                    />
                  )}
                  <text
                    x={placement.x + 12}
                    y={placement.y + 22}
                    fill={isSelected ? 'var(--svg-label-active)' : 'var(--svg-label)'}
                    fontSize="12.5"
                    fontWeight="600"
                    fontFamily="Geist, system-ui, sans-serif"
                  >
                    {meta.shortLabel}
                  </text>
                  <text
                    x={placement.x + 12}
                    y={placement.y + 40}
                    fill="var(--svg-sub)"
                    fontSize="10.2"
                    fontFamily="JetBrains Mono, ui-monospace, monospace"
                  >
                    {placement.sub}
                  </text>
                </motion.g>
              );
            })}

            {/* Subtle terminal port dots along node borders */}
            {CIRCUIT_CONDUITS.map((conduit) => {
              const active = isConduitActive(conduit);
              const fill = active ? 'var(--svg-port-active)' : 'var(--svg-port)';
              return (
                <g key={`${conduit.id}-ports`}>
                  <circle
                    cx={conduit.ports[0][0]}
                    cy={conduit.ports[0][1]}
                    r="2"
                    fill={fill}
                    className="transition-[fill] duration-200"
                  />
                  <circle
                    cx={conduit.ports[1][0]}
                    cy={conduit.ports[1][1]}
                    r="2"
                    fill={fill}
                    className="transition-[fill] duration-200"
                  />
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
                    ? 'border-[var(--rim-active)] bg-[var(--bg-card-active)] shadow-[var(--shadow-glass-btn)]'
                    : 'border-[var(--rim-hairline)] bg-[var(--bg-card-idle)] hover:border-[var(--rim-hover)] hover:bg-[var(--bg-card-hover)]'
                }`}
              >
                {isSelected && (
                  <motion.span
                    layoutId="arch-card-active-win"
                    transition={reduceMotion ? REDUCED_INSTANT : SPRING_NODE}
                    aria-hidden="true"
                    className="pointer-events-none absolute -inset-px rounded-xl border border-[var(--rim-active)]"
                  />
                )}
                <span className="relative z-10 text-[13px] font-semibold leading-snug text-[var(--ink-primary)]">
                  {node.shortLabel}
                </span>
                <span className="font-mono-tabular relative z-10 mt-1 text-[11px] leading-snug text-[var(--ink-muted)]">
                  {node.badge}
                </span>
              </motion.button>
            );
          })}
        </div>

        {/* Selected Module Inspection Strip */}
        <div className="mt-5 flex flex-col justify-between gap-4 border-t border-[var(--rim-hairline)] pt-5 sm:flex-row sm:items-center">
          <div className="flex items-center gap-3.5">
            <img
              src={activeNode.mascotSrc}
              alt=""
              width={40}
              height={40}
              className="h-10 w-10 shrink-0 rounded-[11px] border border-[var(--rim-subtle)]"
            />
            <div>
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-sm font-semibold text-[var(--ink-primary)]">{activeNode.title}</span>
                <code className="font-mono-tabular rounded bg-[var(--bg-code)] px-2 py-0.5 text-[11px] text-[var(--ink-platinum)]">
                  {activeNode.file}
                </code>
                <span className="font-mono-tabular text-[11px] text-[var(--ink-muted)]">
                  {activeNode.badge}
                </span>
              </div>
              <p className="mt-1 text-xs leading-relaxed text-[var(--ink-muted)]">{activeNode.role}</p>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
