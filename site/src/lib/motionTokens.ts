export const EASE_OUT_STRONG = [0.23, 1, 0.32, 1] as const;

/** Sliding pills and rings that the visitor moves. */
export const SPRING_SLIDE = {
  type: 'spring' as const,
  stiffness: 420,
  damping: 34,
};

/** Emblem hover: a little bounce, never on layout. */
export const SPRING_MASCOT = {
  type: 'spring' as const,
  stiffness: 320,
  damping: 20,
};

export const REDUCED_INSTANT = {
  duration: 0.01,
};

/** Shrinking gaps, so a group lands as one wave instead of a metronome. */
export function waveDelay(index: number, first = 0.05): number {
  let total = 0;
  let gap = first;
  for (let i = 0; i < index; i += 1) {
    total += gap;
    gap *= 0.84;
  }
  return Math.min(total, 0.28);
}
