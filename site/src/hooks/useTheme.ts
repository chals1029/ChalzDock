import { useCallback, useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';

export type Theme = 'dark' | 'light';

export const THEME_STORAGE_KEY = 'chalzdock_theme_v1';

const THEME_COLORS: Record<Theme, string> = {
  dark: '#08090B',
  light: '#F8F9FB',
};

function readInitialTheme(): Theme {
  if (typeof document !== 'undefined' && document.documentElement.dataset.theme === 'light') {
    return 'light';
  }
  return 'dark';
}

function applyThemeToDocument(theme: Theme): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.classList.remove(theme === 'light' ? 'dark' : 'light');
  root.classList.add(theme);

  const meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
  if (meta) {
    meta.setAttribute('content', THEME_COLORS[theme]);
  }
}

function persistTheme(theme: Theme): void {
  try {
    localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // Ignore storage failures in restricted browsing contexts
  }
}

export function useTheme() {
  const [theme, setThemeState] = useState<Theme>(readInitialTheme);
  const themeRef = useRef<Theme>(theme);
  const revealSeqRef = useRef(0);
  themeRef.current = theme;

  useEffect(() => {
    applyThemeToDocument(theme);
  }, [theme]);

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key !== THEME_STORAGE_KEY && event.key !== null) return;
      const next: Theme = event.newValue === 'light' ? 'light' : 'dark';
      themeRef.current = next;
      setThemeState(next);
    };

    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);

  const setTheme = useCallback((next: Theme) => {
    themeRef.current = next;
    persistTheme(next);
    setThemeState(next);
  }, []);

  /**
   * With an origin (a pointer click) the new theme opens as a circle from that point.
   * Keyboard use, reduced motion, and browsers without View Transitions switch at once.
   */
  const toggleTheme = useCallback(
    (origin?: { x: number; y: number }) => {
      const next: Theme = themeRef.current === 'light' ? 'dark' : 'light';
      const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      if (!origin || reduced || !document.startViewTransition) {
        setTheme(next);
        return;
      }
      const root = document.documentElement;
      root.style.setProperty('--reveal-x', `${origin.x}px`);
      root.style.setProperty('--reveal-y', `${origin.y}px`);
      const farX = Math.max(origin.x, window.innerWidth - origin.x);
      const farY = Math.max(origin.y, window.innerHeight - origin.y);
      root.style.setProperty('--reveal-r', `${Math.ceil(Math.hypot(farX, farY))}px`);
      root.dataset.themeReveal = '';
      const seq = ++revealSeqRef.current;
      const transition = document.startViewTransition(() => {
        flushSync(() => setTheme(next));
        applyThemeToDocument(next);
      });
      transition.finished
        .catch(() => {})
        .finally(() => {
          if (revealSeqRef.current === seq) {
            delete root.dataset.themeReveal;
          }
        });
    },
    [setTheme]
  );

  return {
    theme,
    isLight: theme === 'light',
    setTheme,
    toggleTheme,
  };
}
