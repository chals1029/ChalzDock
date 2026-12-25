import { useEffect, useRef, useState } from 'react';
import { motion, useInView, useReducedMotion } from 'motion/react';
import { ARCH_SCHEMATIC_NODES, WINDOWS_RELEASE, type ArchNodeId } from '../data/dockData';
import { EASE_OUT_STRONG, REDUCED_INSTANT, SPRING_SLIDE, waveDelay } from '../lib/motionTokens';
import { Reveal, SectionHeader } from './MotionPrimitives';

const VIEW_W = 880;
const VIEW_H = 326;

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

/** Travel speed in viewBox units per second, so long and short traces read as one current. */
const PULSE_SPEED = 210;
const PULSE_LENGTH = 22;
const SVG_NS = 'http://www.w3.org/2000/svg';

/** Samples a trace into `transform` keyframes, then rests until the next cycle. */
function pulseKeyframes(d: string, cycleMs: number): Keyframe[] {
  const path = document.createElementNS(SVG_NS, 'path');
  path.setAttribute('d', d);
  const length = path.getTotalLength();
  const share = Math.min(0.92, ((length / PULSE_SPEED) * 1000) / cycleMs);
  const samples = Math.max(8, Math.round(length / 8));
  const frames: Keyframe[] = [];
  let lastAngle: number | null = null;

  for (let i = 0; i <= samples; i += 1) {
    const at = (i / samples) * length;
    const point = path.getPointAtLength(at);
    const ahead = path.getPointAtLength(Math.min(length, at + 1));
    const behind = path.getPointAtLength(Math.max(0, at - 1));
    let angle = (Math.atan2(ahead.y - behind.y, ahead.x - behind.x) * 180) / Math.PI;
    if (lastAngle !== null) {
      while (angle - lastAngle > 180) angle -= 360;
      while (angle - lastAngle < -180) angle += 360;
    }
    lastAngle = angle;
    const progress = i / samples;
    frames.push({
      offset: progress * share,
      transform: `translate(${point.x}px, ${point.y}px) rotate(${angle}deg)`,
      opacity: progress < 0.12 ? progress / 0.12 : progress > 0.86 ? (1 - progress) / 0.14 : 1,
    });
  }
  frames.push({ offset: 1, transform: String(frames[frames.length - 1].transform), opacity: 0 });
  return frames;
}

interface CircuitPulseProps {
  d: string;
  lit: boolean;
  index: number;
}

function CircuitPulse({ d, lit, index }: CircuitPulseProps) {
  const ref = useRef<SVGGElement | null>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el) return undefined;
    // Lit traces pulse at once and often. The rest tick over quietly, out of step.
    const duration = lit ? 1700 : 6400;
    const animation = el.animate(pulseKeyframes(d, duration), {
      duration,
      delay: lit ? 0 : 500 + index * 730,
      iterations: Infinity,
      fill: 'backwards',
    });
    return () => animation.cancel();
  }, [d, index, lit]);

  return (
    <g ref={ref} opacity={0}>
      <rect
        x={-PULSE_LENGTH}
        y={-1.2}
        width={PULSE_LENGTH}
        height={2.4}
        rx={1.2}
        fill="url(#circuit-pulse-grad)"
      />
    </g>
  );
}

export function ArchitectureFlow() {
  const [selectedId, setSelectedId] = useState<ArchNodeId>('dcomp');
  const [hoveredId, setHoveredId] = useState<ArchNodeId | null>(null);
  const reduceMotion = useReducedMotion() ?? false;
  const schematicRef = useRef<HTMLDivElement | null>(null);
  const seen = useInView(schematicRef, { once: true, amount: 0.2 });
  // Pulses only run while the schematic is on screen.
  const onScreen = useInView(schematicRef, { amount: 0.1 });

  const litId = hoveredId ?? selectedId;
  const activeNode =
    ARCH_SCHEMATIC_NODES.find((node) => node.id === selectedId) ?? ARCH_SCHEMATIC_NODES[0];
  const isLit = (c: CircuitConduit) =>
    litId === c.from || litId === c.to || (litId === 'root' && Boolean(c.mainBus));

  return (
    <section
      id="architecture"
      className="scroll-mt-12 border-t border-[var(--rim-hairline)] py-20 sm:py-28"
    >
      <div className="mx-auto max-w-6xl px-4 sm:px-6">
        <SectionHeader emblem="/brand/settings.png" title="Direct to the Windows GPU.">
          <p className="mt-2 text-[15px] text-[var(--ink-muted)]">
            Pick a part to see its Rust module.
          </p>
        </SectionHeader>

        <div
          ref={schematicRef}
          className="studio-stage hidden w-full rounded-[24px] px-6 py-7 md:block"
        >
          <div className="relative">
            <svg
              viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
              className="block h-auto w-full select-none"
              aria-hidden="true"
            >
              <defs>
                <linearGradient
                  id="circuit-pulse-grad"
                  gradientUnits="userSpaceOnUse"
                  x1={-PULSE_LENGTH}
                  y1="0"
                  x2="0"
                  y2="0"
                >
                  <stop offset="0%" style={{ stopColor: 'var(--svg-streak-0)' }} />
                  <stop offset="70%" style={{ stopColor: 'var(--svg-streak-70)' }} />
                  <stop offset="100%" style={{ stopColor: 'var(--svg-streak-100)' }} />
                </linearGradient>
              </defs>

              {CIRCUIT_CONDUITS.map((conduit) => {
                const lit = isLit(conduit);
                return (
                  <path
                    key={conduit.id}
                    d={conduit.d}
                    fill="none"
                    stroke={lit ? 'var(--svg-conduit-active)' : 'var(--svg-conduit)'}
                    strokeWidth={1.4}
                    strokeDasharray={conduit.dashed ? '4 4' : undefined}
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    className="transition-[stroke] duration-200"
                  />
                );
              })}

              {!reduceMotion &&
                onScreen &&
                CIRCUIT_CONDUITS.map((conduit, idx) => (
                  <CircuitPulse key={conduit.id} d={conduit.d} lit={isLit(conduit)} index={idx} />
                ))}

              {WIN_SVG_NODES.map((node, idx) => {
                const meta = ARCH_SCHEMATIC_NODES.find((n) => n.id === node.id)!;
                const selected = selectedId === node.id;
                const hot = selected || hoveredId === node.id;
                return (
                  <motion.g
                    key={node.id}
                    initial={{ opacity: 0 }}
                    animate={{ opacity: seen ? 1 : 0 }}
                    transition={
                      reduceMotion
                        ? { duration: 0.2 }
                        : { duration: 0.42, delay: waveDelay(idx, 0.06), ease: EASE_OUT_STRONG }
                    }
                  >
                    <rect
                      x={node.x}
                      y={node.y}
                      width={node.w}
                      height={node.h}
                      rx={12}
                      fill={hot ? 'var(--svg-node-fill-active)' : 'var(--svg-node-fill)'}
                      stroke="var(--svg-node-stroke)"
                      className="transition-[fill] duration-150"
                    />
                    <text
                      x={node.x + 13}
                      y={node.y + node.h / 2 - 4}
                      fill={hot ? 'var(--svg-label-active)' : 'var(--svg-label)'}
                      fontSize="12.5"
                      fontWeight="600"
                      fontFamily="Geist, system-ui, sans-serif"
                    >
                      {meta.shortLabel}
                    </text>
                    <text
                      x={node.x + 13}
                      y={node.y + node.h / 2 + 13}
                      fill="var(--svg-sub)"
                      fontSize="10.2"
                      fontFamily="Geist, system-ui, sans-serif"
                    >
                      {node.sub}
                    </text>
                  </motion.g>
                );
              })}
            </svg>

            {/* Real buttons over the drawing: hit area, focus ring, and the sliding selection. */}
            <div role="group" aria-label="Architecture parts" className="absolute inset-0">
              {WIN_SVG_NODES.map((node) => {
                const meta = ARCH_SCHEMATIC_NODES.find((n) => n.id === node.id)!;
                const selected = selectedId === node.id;
                return (
                  <button
                    key={node.id}
                    type="button"
                    aria-pressed={selected}
                    aria-label={meta.title}
                    onClick={() => setSelectedId(node.id)}
                    onPointerEnter={(e) => e.pointerType === 'mouse' && setHoveredId(node.id)}
                    onPointerLeave={() => setHoveredId(null)}
                    style={{
                      left: `${(node.x / VIEW_W) * 100}%`,
                      top: `${(node.y / VIEW_H) * 100}%`,
                      width: `${(node.w / VIEW_W) * 100}%`,
                      height: `${(node.h / VIEW_H) * 100}%`,
                    }}
                    className="absolute cursor-pointer rounded-[15px]"
                  >
                    {selected && (
                      <motion.span
                        layoutId="arch-selection"
                        transition={reduceMotion ? REDUCED_INSTANT : SPRING_SLIDE}
                        aria-hidden="true"
                        className="absolute inset-0 rounded-[15px] border-[1.5px] border-[var(--svg-node-stroke-active)]"
                      />
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        </div>

        <div
          role="group"
          aria-label="Architecture parts"
          className="grid grid-cols-2 gap-2 md:hidden"
        >
          {ARCH_SCHEMATIC_NODES.map((node) => {
            const selected = selectedId === node.id;
            return (
              <button
                key={node.id}
                type="button"
                aria-pressed={selected}
                onClick={() => setSelectedId(node.id)}
                className={`press min-h-[52px] rounded-xl border px-3.5 py-2.5 text-left text-[13px] font-semibold leading-snug ${
                  selected
                    ? 'border-[var(--rim-active)] bg-[var(--bg-card-active)] text-[var(--ink-primary)]'
                    : 'border-[var(--rim-hairline)] bg-[var(--bg-card-idle)] text-[var(--ink-secondary)]'
                }`}
              >
                {node.shortLabel}
              </button>
            );
          })}
        </div>

        <Reveal className="mt-7 min-h-[104px]">
          <motion.div
            key={activeNode.id}
            initial={{ opacity: 0, transform: reduceMotion ? 'none' : 'translateY(6px)' }}
            animate={{ opacity: 1, transform: reduceMotion ? 'none' : 'translateY(0px)' }}
            transition={{ duration: 0.24, ease: EASE_OUT_STRONG }}
            className="flex items-start gap-4"
            aria-live="polite"
          >
            <img
              src={activeNode.mascotSrc}
              alt=""
              width={48}
              height={48}
              className="h-12 w-12 shrink-0 rounded-[13px]"
            />
            <div className="min-w-0">
              <h3 className="text-lg font-semibold tracking-[-0.02em] text-[var(--ink-primary)]">
                {activeNode.title}
              </h3>
              <p className="mt-1 max-w-2xl text-[15px] leading-relaxed text-[var(--ink-muted)]">
                {activeNode.role}
              </p>
              <code className="font-mono-tabular mt-2 inline-block text-[13px] text-[var(--ink-secondary)]">
                {activeNode.file}
              </code>
            </div>
          </motion.div>
        </Reveal>
      </div>
    </section>
  );
}
