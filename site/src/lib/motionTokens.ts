export const EASE_OUT_STRONG = [0.23, 1, 0.32, 1] as const;
export const EASE_IN_OUT = [0.77, 0, 0.175, 1] as const;
export const EASE_DRAWER = [0.32, 0.72, 0, 1] as const;
export const EASE_ELECTRON_CRAWL = [0.22, 0.61, 0.36, 1] as const;

export const SPRING_RACE = {
  type: 'spring' as const,
  stiffness: 420,
  damping: 28,
};

export const SPRING_NODE = {
  type: 'spring' as const,
  stiffness: 400,
  damping: 30,
};

export const SPRING_MASCOT = {
  type: 'spring' as const,
  stiffness: 320,
  damping: 20,
};

export const RACE_WPF_TRANSITION = {
  duration: 0.54,
  ease: EASE_OUT_STRONG,
};

export const RACE_ELECTRON_TRANSITION = {
  duration: 0.98,
  ease: EASE_ELECTRON_CRAWL,
};

export const REDUCED_INSTANT = {
  duration: 0.01,
};
