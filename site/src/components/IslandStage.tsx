import { useCallback, useEffect, useRef, useState } from 'react';
import { motion, useReducedMotion } from 'motion/react';
import { ChevronsDownUp, ChevronsUpDown } from 'lucide-react';
import { REDUCED_INSTANT, SPRING_SLIDE } from '../lib/motionTokens';

type IslandStyle = 'island' | 'notch';

const STYLES: Array<{ id: IslandStyle; label: string }> = [
  { id: 'island', label: 'Dynamic Island' },
  { id: 'notch', label: 'Top Notch' },
];

/** The pill lands as the dock rises, then opens. A click at any point takes over. */
const PILL_AT_MS = 480;
const OPEN_AT_MS = 1080;

/**
 * Working model of a desktop: Island on the top edge, dock on the bottom one. Everything is a
 * real ChalzDock render (`v196_*` captures). Both Island styles are stacked on one plate, whose `clip-path` does the
 * pill, hub, and notch shapes (see `.isl` in index.css). CSS transitions retarget from wherever
 * they are, so it can be interrupted.
 */
export function IslandStage() {
  const reduceMotion = useReducedMotion() ?? false;
  const [style, setStyle] = useState<IslandStyle>('island');
  const [arrived, setArrived] = useState(reduceMotion);
  const [open, setOpen] = useState(reduceMotion);
  const timers = useRef<number[]>([]);

  const takeOver = useCallback(() => {
    timers.current.forEach((id) => window.clearTimeout(id));
    timers.current = [];
    setArrived(true);
  }, []);

  useEffect(() => {
    if (reduceMotion) {
      takeOver();
      setOpen(true);
      return undefined;
    }
    timers.current = [
      window.setTimeout(() => setArrived(true), PILL_AT_MS),
      window.setTimeout(() => setOpen(true), OPEN_AT_MS),
    ];
    return () => timers.current.forEach((id) => window.clearTimeout(id));
  }, [reduceMotion, takeOver]);

  const chooseStyle = (next: IslandStyle) => {
    takeOver();
    setStyle(next);
    setOpen(true);
  };

  const toggleOpen = () => {
    takeOver();
    setOpen((v) => !v);
  };

  const ToggleIcon = open ? ChevronsDownUp : ChevronsUpDown;

  return (
    <figure className="desk-frame">
      <div className="desk">
        <div aria-hidden="true" className="desk-aurora motion-continuous" />

        <div
          className="isl"
          data-style={style}
          data-open={open}
          data-arrived={arrived}
        >
          <div aria-hidden="true" className="isl-shadow" />
          {/* Pointer shortcut only: the icon button below is the keyboard and screen reader control. */}
          <div className="isl-plate" onClick={toggleOpen}>
            <img
              src="/screens/v196_cut_hub_island.webp"
              alt={
                style === 'island' && open
                  ? 'ChalzDock Home Hub as a floating Dynamic Island: media, weather, stats, AI usage, Creator Pulse, and eight more modules'
                  : ''
              }
              width={1200}
              height={636}
              decoding="async"
              fetchPriority="high"
              draggable={false}
              className="isl-hub"
              data-for="island"
            />
            <img
              src="/screens/v196_cut_hub_notch.webp"
              alt={
                style === 'notch' && open
                  ? 'The same Home Hub as a Top Notch, flush with the top edge of the screen'
                  : ''
              }
              width={1200}
              height={636}
              decoding="async"
              draggable={false}
              className="isl-hub"
              data-for="notch"
            />
            {STYLES.map((s) => (
              <img
                key={s.id}
                src={`/screens/v196_cut_pill_${s.id}.webp`}
                alt={
                  !open && s.id === style
                    ? `Collapsed ${s.label} showing the time and weather`
                    : ''
                }
                width={372}
                height={90}
                decoding="async"
                draggable={false}
                className="isl-pill"
                data-for={s.id}
              />
            ))}
          </div>
        </div>

        <div className="desk-dock" data-arrived={arrived}>
          <picture>
            <source media="(max-width: 600px)" srcSet="/screens/v196_cut_dock_compact.webp" />
            <img
              src="/screens/v196_cut_dock.webp"
              alt="The ChalzDock dock along the bottom edge of the screen, with sample apps and a clock"
              width={1829}
              height={104}
              decoding="async"
              fetchPriority="high"
              draggable={false}
            />
          </picture>
        </div>
      </div>

      <div className="desk-controls">
        <div role="group" aria-label="Island style" className="desk-segment">
          {STYLES.map((s) => {
            const selected = s.id === style;
            return (
              <button
                key={s.id}
                type="button"
                aria-pressed={selected}
                onClick={() => chooseStyle(s.id)}
                className={`press relative rounded-full px-3.5 py-2 text-[13px] font-medium sm:px-4 ${
                  selected
                    ? 'text-[var(--tab-pill-ink)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink-primary)]'
                }`}
              >
                {selected && (
                  <motion.span
                    layoutId="island-style-pill"
                    transition={reduceMotion ? REDUCED_INSTANT : SPRING_SLIDE}
                    aria-hidden="true"
                    className="absolute inset-0 rounded-full bg-[var(--tab-pill-bg)]"
                  />
                )}
                <span className="relative z-10 whitespace-nowrap">{s.label}</span>
              </button>
            );
          })}
        </div>
        <button
          type="button"
          aria-expanded={open}
          aria-label={open ? 'Collapse Island' : 'Expand Island'}
          title={open ? 'Collapse' : 'Expand'}
          onClick={toggleOpen}
          className="press desk-icon-button"
        >
          <ToggleIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      </div>
      <figcaption className="mt-3 text-center text-xs text-[var(--ink-muted)]">
        Real ChalzDock interface, sample data
      </figcaption>
    </figure>
  );
}
