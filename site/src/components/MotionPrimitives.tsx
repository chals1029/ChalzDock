import {
  useEffect,
  useRef,
  useState,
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
import { EASE_OUT_STRONG, REDUCED_INSTANT, SPRING_MASCOT } from '../lib/motionTokens';

/** 2px scroll indicator along the top edge. Animates `scaleX` only. */
export function ScrollProgressBeam({ className = '' }: { className?: string }) {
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
      className={`scroll-progress-beam pointer-events-none h-[2px] w-full origin-left ${className}`}
    />
  );
}

export interface RevealProps {
  children: ReactNode;
  className?: string;
  delay?: number;
  distance?: number;
}

/**
 * One-time viewport entrance. Uses a full `transform` string so the browser can run it
 * off the main thread; reduced motion keeps the fade and drops the travel.
 */
export function Reveal({ children, className, delay = 0, distance = 14 }: RevealProps) {
  const prefersReduced = useReducedMotion() ?? false;
  return (
    <motion.div
      initial={{ opacity: 0, transform: `translateY(${prefersReduced ? 0 : distance}px)` }}
      whileInView={{ opacity: 1, transform: 'translateY(0px)' }}
      viewport={{ once: true, amount: 0.2 }}
      transition={
        prefersReduced ? { duration: 0.2 } : { duration: 0.5, delay, ease: EASE_OUT_STRONG }
      }
      className={className}
    >
      {children}
    </motion.div>
  );
}

export interface SectionHeaderProps {
  emblem: string;
  title: string;
  children?: ReactNode;
}

export function SectionHeader({ emblem, title, children }: SectionHeaderProps) {
  const prefersReduced = useReducedMotion() ?? false;
  return (
    <Reveal className="mb-10 flex items-center gap-4 sm:mb-12 sm:gap-5">
      <motion.img
        src={emblem}
        alt=""
        width={52}
        height={52}
        whileHover={prefersReduced ? undefined : { rotate: -5, scale: 1.05 }}
        transition={prefersReduced ? REDUCED_INSTANT : SPRING_MASCOT}
        className="h-11 w-11 shrink-0 rounded-[13px] shadow-[var(--shadow-emblem)] sm:h-[52px] sm:w-[52px]"
      />
      <div className="min-w-0">
        <h2 className="text-balance text-[1.7rem] font-bold leading-[1.05] tracking-[-0.035em] text-[var(--ink-primary)] sm:text-[2.6rem]">
          {title}
        </h2>
        {children}
      </div>
    </Reveal>
  );
}

export interface NumberTickerProps {
  value: number;
  decimals?: number;
  prefix?: string;
  suffix?: string;
  className?: string;
}

/**
 * Tabular counter. The spring writes straight to `textContent`, so counting never
 * re-renders React. Assistive tech reads the final value only.
 */
export function NumberTicker({
  value,
  decimals = 0,
  prefix = '',
  suffix = '',
  className = '',
}: NumberTickerProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const ref = useRef<HTMLSpanElement | null>(null);
  const isInView = useInView(ref, { once: true, amount: 0.4 });
  const format = (n: number) => `${prefix}${Math.max(0, n).toFixed(decimals)}${suffix}`;

  // Start near the target: quick to read, still visibly counting.
  const [start] = useState(() => (prefersReduced ? value : value * 0.4));
  const [startLabel] = useState(() => format(start));
  const target = useMotionValue(start);
  const spring = useSpring(target, { stiffness: 120, damping: 24, mass: 0.7 });

  useEffect(() => {
    const write = (n: number) => {
      if (ref.current) ref.current.textContent = `${prefix}${Math.max(0, n).toFixed(decimals)}${suffix}`;
    };
    if (prefersReduced) {
      write(value);
      return undefined;
    }
    const unsubscribe = spring.on('change', write);
    if (isInView) target.set(value);
    return unsubscribe;
  }, [decimals, isInView, prefersReduced, prefix, spring, suffix, target, value]);

  return (
    <span className={`inline-block tabular-nums ${className}`}>
      <span className="sr-only">{format(value)}</span>
      <span ref={ref} aria-hidden="true">
        {startLabel}
      </span>
    </span>
  );
}

export interface WordRiseProps {
  text: string;
  className?: string;
  baseDelayMs?: number;
}

/** Headline entrance: each word rises out of its own line box (`transform` only, CSS-driven). */
export function WordRise({ text, className = '', baseDelayMs = 0 }: WordRiseProps) {
  const words = text.split(' ');
  let delay = baseDelayMs;
  return (
    <h1 className={className}>
      {words.map((word, idx) => {
        const at = delay;
        delay += Math.max(26, 54 - idx * 4);
        return (
          <span key={`${word}-${idx}`}>
            <span className="word-mask">
              <span className="word-rise" style={{ animationDelay: `${at}ms` }}>
                {word}
              </span>
            </span>{' '}
          </span>
        );
      })}
    </h1>
  );
}

export interface SpotlightCardProps {
  children: ReactNode;
  className?: string;
  spotSize?: number;
}

/**
 * Brushed-platinum sheen that follows a mouse. The gradient sits on a fixed-size leaf that
 * moves with `transform`, so tracking never repaints the card.
 */
export function SpotlightCard({ children, className = '', spotSize = 300 }: SpotlightCardProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const overlayRef = useRef<HTMLDivElement | null>(null);

  const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const overlay = overlayRef.current;
    if (prefersReduced || e.pointerType !== 'mouse' || !overlay) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left - spotSize;
    const y = e.clientY - rect.top - spotSize;
    overlay.style.transform = `translate3d(${x}px, ${y}px, 0)`;
    overlay.style.opacity = '1';
  };

  const handlePointerLeave = () => {
    if (overlayRef.current) overlayRef.current.style.opacity = '0';
  };

  return (
    <div
      onPointerMove={handlePointerMove}
      onPointerLeave={handlePointerLeave}
      className={`relative overflow-hidden ${className}`}
    >
      <div
        ref={overlayRef}
        aria-hidden="true"
        style={{ width: spotSize * 2, height: spotSize * 2 } as CSSProperties}
        className="spotlight-overlay pointer-events-none absolute left-0 top-0 z-0 opacity-0"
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

/** Slight pull toward a mouse (max 5px). Off for touch and reduced motion. */
export function MagneticButton({ children, className = '', maxPull = 5 }: MagneticButtonProps) {
  const prefersReduced = useReducedMotion() ?? false;
  const rawX = useMotionValue(0);
  const rawY = useMotionValue(0);
  const x = useSpring(rawX, { stiffness: 320, damping: 22, mass: 0.35 });
  const y = useSpring(rawY, { stiffness: 320, damping: 22, mass: 0.35 });

  const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (prefersReduced || e.pointerType !== 'mouse') return;
    const rect = e.currentTarget.getBoundingClientRect();
    const relX = (e.clientX - (rect.left + rect.width / 2)) / (rect.width / 2);
    const relY = (e.clientY - (rect.top + rect.height / 2)) / (rect.height / 2);
    rawX.set(Math.max(-1, Math.min(1, relX)) * maxPull);
    rawY.set(Math.max(-1, Math.min(1, relY)) * maxPull);
  };

  const resetPosition = () => {
    rawX.set(0);
    rawY.set(0);
  };

  return (
    <motion.div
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
