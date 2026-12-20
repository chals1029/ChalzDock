import {
  useEffect,
  useMemo,
  useRef,
  type CSSProperties,
  type PointerEvent,
  type ReactNode,
} from 'react';
import {
  motion,
  useInView,
  useMotionValue,
  useReducedMotion,
  useScroll,
  useSpring,
} from 'motion/react';

const BLUR_REVEAL_EASE = [0.16, 1, 0.3, 1] as const;

export interface ScrollProgressBeamProps {
  className?: string;
}

/**
 * 2px brushed-platinum scroll indicator pinned along the top edge.
 * Strictly animates `transform: scaleX(...)` via MotionValue.
 */
export function ScrollProgressBeam({ className = '' }: ScrollProgressBeamProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const { scrollYProgress } = useScroll();
  const smoothScaleX = useSpring(scrollYProgress, {
    stiffness: 260,
    damping: 34,
    restDelta: 0.001,
  });

  return (
    <motion.div
      aria-hidden="true"
      style={{ scaleX: prefersReduced ? scrollYProgress : smoothScaleX }}
      className={`pointer-events-none h-[2px] w-full origin-left bg-gradient-to-r from-white/25 via-[#E4E4E7] to-white/95 shadow-[0_0_12px_rgba(228,228,231,0.35)] ${className}`}
    />
  );
}

export interface NumberTickerProps {
  value: number;
  decimals?: number;
  prefix?: string;
  suffix?: string;
  className?: string;
  formatLocale?: boolean;
}

function formatNumericValue(value: number, decimals: number, formatLocale: boolean): string {
  if (!formatLocale) {
    return value.toFixed(decimals);
  }
  return new Intl.NumberFormat('en-US', {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  }).format(value);
}

/**
 * Spring-driven tabular counter that writes directly to `textContent` on change
 * (zero React state updates per frame) and renders the final value immediately
 * when `prefers-reduced-motion` is enabled.
 */
export function NumberTicker({
  value,
  decimals = 0,
  prefix = '',
  suffix = '',
  className = '',
  formatLocale = true,
}: NumberTickerProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const ref = useRef<HTMLSpanElement | null>(null);
  const isInView = useInView(ref, { once: true, amount: 0.4 });
  const hasAnimatedRef = useRef(false);

  const startValue = useMemo(() => {
    if (prefersReduced) return value;
    // Start close enough to feel crisp while still visibly counting up
    return value > 10 ? Math.floor(value * 0.25) : 0;
  }, [prefersReduced, value]);

  const motionVal = useMotionValue(startValue);
  const springVal = useSpring(motionVal, {
    stiffness: 110,
    damping: 24,
    mass: 0.7,
  });

  const finalLabel = `${prefix}${formatNumericValue(value, decimals, formatLocale)}${suffix}`;

  useEffect(() => {
    if (prefersReduced) {
      if (ref.current) {
        ref.current.textContent = finalLabel;
      }
      return;
    }

    if (isInView) {
      hasAnimatedRef.current = true;
      motionVal.set(value);
    }
  }, [isInView, value, prefersReduced, motionVal, finalLabel]);

  useEffect(() => {
    if (prefersReduced) return;

    const unsubscribe = springVal.on('change', (latest) => {
      if (!ref.current) return;
      const clamped = Math.max(0, latest);
      const formatted = formatNumericValue(
        decimals === 0 ? Math.round(clamped) : clamped,
        decimals,
        formatLocale
      );
      ref.current.textContent = `${prefix}${formatted}${suffix}`;
    });

    return unsubscribe;
  }, [springVal, decimals, formatLocale, prefix, suffix, prefersReduced]);

  useEffect(() => {
    if (hasAnimatedRef.current && !prefersReduced) {
      motionVal.set(value);
    }
  }, [value, motionVal, prefersReduced]);

  return (
    <span
      ref={ref}
      aria-label={finalLabel}
      className={`font-mono-tabular inline-block ${className}`}
    >
      {finalLabel}
    </span>
  );
}

export interface BlurTextRevealProps {
  text: string;
  as?: 'h1' | 'h2' | 'p' | 'span';
  className?: string;
  style?: CSSProperties;
  baseDelay?: number;
  staggerMs?: number;
}

/**
 * Choreographed word-by-word entrance (`opacity`, `y`, and 6px `blur`).
 * Uses a subtle decelerating stagger so the headline reads as one wave rather
 * than a uniform metronome, and renders cleanly with no motion under reduced motion.
 */
export function BlurTextReveal({
  text,
  as = 'h1',
  className = '',
  style,
  baseDelay = 0,
  staggerMs = 42,
}: BlurTextRevealProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const words = useMemo(() => text.split(' '), [text]);
  const Tag = as;

  if (prefersReduced) {
    return (
      <Tag className={className} style={style}>
        {text}
      </Tag>
    );
  }

  return (
    <Tag className={className} style={style}>
      {words.map((word, idx) => {
        // Slightly tighten gaps on later words for an organic wave cadence (~42ms base)
        const stepSec = (staggerMs / 1000) * Math.max(0.72, 1 - idx * 0.025);
        const delay = baseDelay + idx * stepSec;

        return (
          <span key={`${word}-${idx}`} className="inline-block">
            <motion.span
              initial={{ opacity: 0, y: 16, filter: 'blur(6px)' }}
              animate={{ opacity: 1, y: 0, filter: 'blur(0px)' }}
              transition={{
                duration: 0.48,
                delay,
                ease: BLUR_REVEAL_EASE,
              }}
              className="inline-block"
            >
              {word}
            </motion.span>
            {idx < words.length - 1 ? '\u00A0' : null}
          </span>
        );
      })}
    </Tag>
  );
}

export interface BorderBeamProps {
  className?: string;
  duration?: number;
}

/**
 * Composite-only rotating platinum light beam masked strictly to a 1px rounded border.
 * Rotates an oversized centered conic-gradient rotor via `transform: rotate(...)`
 * (zero `@property` gradient repaints, zero JS loop; paused under reduced motion).
 */
export function BorderBeam({ className = '', duration = 7.5 }: BorderBeamProps) {
  return (
    <div
      aria-hidden="true"
      className={`border-beam-mask pointer-events-none absolute inset-0 z-20 overflow-hidden rounded-[inherit] ${className}`}
    >
      <div
        style={{ '--beam-duration': `${duration}s` } as CSSProperties}
        className="border-beam-rotor"
      />
    </div>
  );
}

export interface SpotlightCardProps {
  children: ReactNode;
  className?: string;
  spotSize?: number;
}

/**
 * Pointer-tracked brushed-platinum specular glass sheen.
 * Writes `--spot-x` / `--spot-y` directly onto the leaf overlay DOM node
 * (zero React re-renders and zero inherited CSS variable cascade on children).
 */
export function SpotlightCard({
  children,
  className = '',
  spotSize = 280,
}: SpotlightCardProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const containerRef = useRef<HTMLDivElement | null>(null);
  const overlayRef = useRef<HTMLDivElement | null>(null);

  const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (prefersReduced || e.pointerType !== 'mouse') return;
    const container = containerRef.current;
    const overlay = overlayRef.current;
    if (!container || !overlay) return;

    const rect = container.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;

    overlay.style.setProperty('--spot-x', `${x}px`);
    overlay.style.setProperty('--spot-y', `${y}px`);
    overlay.style.opacity = '1';
  };

  const handlePointerLeave = () => {
    const overlay = overlayRef.current;
    if (!overlay) return;
    overlay.style.opacity = '0';
  };

  return (
    <div
      ref={containerRef}
      onPointerMove={handlePointerMove}
      onPointerLeave={handlePointerLeave}
      className={`relative overflow-hidden ${className}`}
    >
      <div
        ref={overlayRef}
        aria-hidden="true"
        style={{ '--spot-size': `${spotSize}px` } as CSSProperties}
        className="spotlight-overlay pointer-events-none absolute inset-0 z-0 opacity-0"
      />
      <div className="relative z-10 h-full">{children}</div>
    </div>
  );
}

export interface MagneticButtonProps {
  children: ReactNode;
  className?: string;
  maxPull?: number;
}

/**
 * Subtle spring magnetic pull (clamped to ±5px, fine pointers only, disabled under reduced motion).
 */
export function MagneticButton({
  children,
  className = '',
  maxPull = 5,
}: MagneticButtonProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const wrapperRef = useRef<HTMLDivElement | null>(null);
  const rawX = useMotionValue(0);
  const rawY = useMotionValue(0);
  const x = useSpring(rawX, { stiffness: 320, damping: 22, mass: 0.35 });
  const y = useSpring(rawY, { stiffness: 320, damping: 22, mass: 0.35 });

  const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (prefersReduced || e.pointerType !== 'mouse') return;
    const el = wrapperRef.current;
    if (!el) return;

    const rect = el.getBoundingClientRect();
    const relX = (e.clientX - (rect.left + rect.width / 2)) / (rect.width / 2);
    const relY = (e.clientY - (rect.top + rect.height / 2)) / (rect.height / 2);

    const clampedX = Math.max(-1, Math.min(1, relX)) * maxPull;
    const clampedY = Math.max(-1, Math.min(1, relY)) * maxPull;

    rawX.set(clampedX);
    rawY.set(clampedY);
  };

  const resetPosition = () => {
    rawX.set(0);
    rawY.set(0);
  };

  return (
    <motion.div
      ref={wrapperRef}
      onPointerMove={handlePointerMove}
      onPointerLeave={resetPosition}
      onPointerCancel={resetPosition}
      style={prefersReduced ? undefined : { x, y }}
      className={`inline-flex ${className}`}
    >
      {children}
    </motion.div>
  );
}
